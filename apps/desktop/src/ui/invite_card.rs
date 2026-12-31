//! The invite embed in messages (`features/messaging/elements/Invite.tsx`):
//! a chat message that is nothing but one of our invite links shows the
//! server, its members and Join. An expired or unknown code says so; a
//! server you are in opens.
//!
//! ```text
//! [ (icon) Server name              [ Join ] ]
//! [        12 members                        ]
//! ```
//!
//! Each code is fetched once (`GET /invites/:code`, no retries, the web's
//! `useQuery` with every refetch off) and kept in a global map, so the card
//! does not fetch again while the chat scrolls or re-renders.

use std::collections::HashMap;
use std::rc::Rc;

use gpui::{
    AnyElement, App, Entity, FontWeight, Global, IntoElement, ParentElement, SharedString, Styled,
    Window, div, prelude::FluentBuilder, px,
};
use gpui_component::v_flex;
use zrzur_core::models as v0;
use zrzur_i18n::t;

use crate::state::AppState;
use crate::ui::avatar::file_url;
use crate::ui::kit::avatar::Avatar;
use crate::ui::kit::button::{Button, ButtonVariant};
use crate::ui::modals::frame;
use crate::ui::settings::parts::hrow;
use crate::ui::{colors, is_rtl, tf};

#[derive(Clone)]
enum Load {
    Loading,
    /// the request failed: expired, unknown or unreachable
    Invalid,
    Ready(Rc<v0::InviteResponse>),
}

#[derive(Clone)]
struct Entry {
    load: Load,
    /// `join.isPending`
    joining: bool,
    /// a private server recorded a request instead of a membership
    requested: bool,
}

#[derive(Default)]
struct Cache(HashMap<String, Entry>);
impl Global for Cache {}

fn update_entry(cx: &mut App, code: &str, f: impl FnOnce(&mut Entry)) {
    if let Some(e) = cx.default_global::<Cache>().0.get_mut(code) {
        f(e);
    }
    cx.refresh_windows();
}

/// The cached state of `code`; the first look starts the fetch.
fn entry(state: &Entity<AppState>, code: &str, cx: &mut App) -> Entry {
    if let Some(e) = cx.default_global::<Cache>().0.get(code) {
        return e.clone();
    }
    let e = Entry {
        load: Load::Loading,
        joining: false,
        requested: false,
    };
    cx.default_global::<Cache>()
        .0
        .insert(code.to_owned(), e.clone());
    fetch(state, code, cx);
    e
}

fn fetch(state: &Entity<AppState>, code: &str, cx: &mut App) {
    // signed out: the card stays loading, as the web's query waits
    let Some(api) = state.read(cx).api.clone() else {
        return;
    };
    let code = code.to_owned();
    cx.spawn(async move |cx| {
        let key = code.clone();
        let result = crate::runtime::run(async move { api.invite(&key).await }).await;
        let load = match result {
            Ok(Ok(invite)) => Load::Ready(Rc::new(invite)),
            _ => Load::Invalid,
        };
        let _ = cx.update(|cx| update_entry(cx, &code, |e| e.load = load));
    })
    .detach();
}

/// Forgets a code so the next render fetches it again (development).
pub fn forget(code: &str, cx: &mut App) {
    cx.default_global::<Cache>().0.remove(code);
    cx.refresh_windows();
}

/// `server().join()`: joins with the code (or records a request for a
/// private server) and opens the server.
pub fn join(state: &Entity<AppState>, code: &str, _window: &mut Window, cx: &mut App) {
    let Some(api) = state.read(cx).api.clone() else {
        return;
    };
    match cx.default_global::<Cache>().0.get(code) {
        Some(e) if !e.joining => {}
        _ => return,
    }
    update_entry(cx, code, |e| e.joining = true);
    let code = code.to_owned();
    let state = state.clone();
    cx.spawn(async move |cx| {
        let key = code.clone();
        let result = crate::runtime::run(async move { api.join_invite(&key).await }).await;
        let _ = cx.update(|cx| {
            let mut requested = false;
            match result {
                Ok(Ok(v0::InviteJoinResponse::Server { server, channels })) => {
                    state.update(cx, |s, cx| s.joined_server(server, channels, cx));
                }
                Ok(Ok(v0::InviteJoinResponse::JoinRequest { .. })) => requested = true,
                Ok(Ok(v0::InviteJoinResponse::Group { channel, .. })) => {
                    let id = channel.id().to_owned();
                    state.update(cx, |s, cx| {
                        s.upsert_channel(channel, cx);
                        s.navigate(crate::state::Route::Conversation(id), cx);
                    });
                }
                Ok(Err(e)) => state.update(cx, |s, cx| {
                    s.show_error(crate::ui::modals::error_message(&e), cx)
                }),
                Err(e) => state.update(cx, |s, cx| s.show_error(e.to_string(), cx)),
            }
            update_entry(cx, &code, |e| {
                e.joining = false;
                e.requested |= requested;
            });
        });
    })
    .detach();
}

/// The invite code of a chat message that is nothing but one of our invite
/// links (`anchors.tsx`: the card only for a plain link message; a link in a
/// sentence stays a link). None for anything else.
pub fn message_invite_code(content: &str) -> Option<String> {
    let href = content.trim();
    if href.is_empty() || href.contains(char::is_whitespace) {
        return None;
    }
    let url = url::Url::parse(href).ok()?;
    crate::ui::modals::misc::own_invite_code(&url)
}

/// `Line`: 13/18 in `--z-fg-muted`.
fn line(color: gpui::Hsla, s: impl Into<SharedString>) -> gpui::Div {
    div()
        .text_size(px(13.))
        .line_height(px(18.))
        .text_color(color)
        .child(s.into())
}

/// The card for `code` (`Invite.tsx`): loading, invalid, a server to join
/// (or one you are in, or a request sent), or another kind of invite.
pub fn render(
    state: &Entity<AppState>,
    code: &str,
    _window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let p = colors(cx);
    let rtl = is_rtl();
    let e = entry(state, code, cx);
    let id = |part: &str| SharedString::from(format!("invite-card-{part}-{code}"));

    // `Info`: flex 1 1 160, column gap 4
    let info = || {
        v_flex()
            .flex_1()
            .flex_basis(px(160.))
            .min_w_0()
            .gap(px(4.))
            .when(rtl, |d| d.text_right())
    };
    // `Name`: semibold `--z-fg-primary`, one line
    let fg = p.fg_primary;
    let name = move |s: String| {
        div()
            .w_full()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(fg)
            .child(div().truncate().child(s))
    };
    // `action`: at the row's end
    let action = || {
        div()
            .flex_none()
            .when(rtl, |d| d.mr_auto())
            .when(!rtl, |d| d.ml_auto())
    };

    let base = hrow()
        .flex_wrap()
        .items_center()
        .gap(px(12.))
        .w_full()
        .max_w(px(420.))
        .min_h(px(72.))
        .my(px(4.))
        .px(px(16.))
        .py(px(12.))
        .rounded(px(frame::BOX_RADIUS))
        .bg(frame::box_bg())
        .border_1()
        .border_color(frame::box_border());

    match &e.load {
        // fallback: the spinner (a full-width line, at least 40 high), then the text
        Load::Loading => base
            .child(
                div()
                    .w_full()
                    .h(px(40.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(crate::ui::kit::progress::spinner(
                        id("spin"),
                        28.,
                        p.accent,
                        cx,
                    )),
            )
            .child(line(p.fg_muted, t("Loading…").into_owned()))
            .into_any_element(),
        Load::Invalid => base
            .child(
                info()
                    .child(name(t("Invalid invite").into_owned()))
                    .child(line(
                        p.fg_muted,
                        t("This invite has expired or doesn't exist.").into_owned(),
                    )),
            )
            .into_any_element(),
        Load::Ready(invite) => match invite.as_ref() {
            v0::InviteResponse::Server {
                server_id,
                server_name,
                server_icon,
                member_count,
                server_access,
                ..
            } => {
                let s = state.read(cx);
                let member = s.store.servers.contains_key(server_id);
                let approval = matches!(server_access, Some(a) if format!("{a:?}") == "Approval");
                let icon = server_icon.as_ref().and_then(|f| file_url(s, f));
                let subline = if member {
                    t("You're a member").into_owned()
                } else {
                    tf(
                        "{0, plural, one {# member} other {# members}}",
                        &[(*member_count).into()],
                    )
                };
                let button = if member {
                    let st = state.clone();
                    let sid = server_id.clone();
                    Button::new(id("open"))
                        .label(t("Open server").into_owned())
                        .variant(ButtonVariant::Tonal)
                        .on_click(move |_, _, cx| st.update(cx, |s, cx| s.open_server(&sid, cx)))
                } else if e.requested {
                    Button::new(id("requested"))
                        .label(t("Requested").into_owned())
                        .disabled(true)
                } else {
                    let st = state.clone();
                    let c = code.to_owned();
                    Button::new(id("join"))
                        .label(
                            if approval {
                                t("Request to join")
                            } else {
                                t("Join")
                            }
                            .into_owned(),
                        )
                        .disabled(e.joining)
                        .on_click(move |_, window, cx| join(&st, &c, window, cx))
                };
                base.child(Avatar::new(icon, server_name.clone(), 48.).shape(crate::ui::kit::avatar::AvatarShape::RoundedSquare))
                    .child(
                        info()
                            .child(name(server_name.clone()))
                            .child(line(p.fg_muted, subline)),
                    )
                    .child(action().child(button))
                    .into_any_element()
            }
            // an invite of another kind: the invite page shows it
            _ => {
                let st = state.clone();
                let c = code.to_owned();
                base.child(
                    info()
                        .child(name(t("Invite link").into_owned()))
                        .child(line(
                            p.fg_muted,
                            t("Open this invite to see where it leads.").into_owned(),
                        )),
                )
                .child(
                    action().child(
                        Button::new(id("other"))
                            .label(t("Open invite").into_owned())
                            .variant(ButtonVariant::Tonal)
                            .on_click(move |_, window, cx| {
                                crate::ui::modals::invite_preview(window, cx, &st, &c)
                            }),
                    ),
                )
                .into_any_element()
            }
        },
    }
}

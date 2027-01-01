//! The invite embed in messages (`features/messaging/elements/Invite.tsx`):
//! a chat message that is nothing but one of our invite links shows the
//! server, its members and Join. An expired or unknown code says so; a
//! server you are in opens.
//!
//! The card is the one a server's tag opens (`profile/server_card.rs`):
//! banner, icon over its edge, name, who is online, since when, what it is
//! about, and one button across. "Show details" opens the whole text and the
//! server's keywords.
//!
//! Each code is fetched once (`GET /invites/:code`, no retries, the web's
//! `useQuery` with every refetch off) and kept in a global map, so the card
//! does not fetch again while the chat scrolls or re-renders.

use std::collections::HashMap;
use std::rc::Rc;

use gpui::{
    AnyElement, App, Entity, FontWeight, Global, InteractiveElement, IntoElement, ParentElement,
    SharedString, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px,
};
use gpui_component::v_flex;
use zrzur_core::models as v0;
use zrzur_i18n::t;

use crate::state::AppState;
use crate::ui::kit::button::{Button, ButtonVariant};
use crate::ui::modals::frame;
use crate::ui::profile::server_card::Profile;
use crate::ui::side::Side as _;
use crate::ui::{colors, is_rtl};

#[derive(Clone)]
enum Load {
    Loading,
    /// the request failed: expired, unknown or unreachable
    Invalid,
    Ready(Rc<Lead>),
}

/// Where the invitation leads
enum Lead {
    Server {
        id: String,
        card: Profile,
    },
    /// a group: its own page shows it
    Other,
}

#[derive(Clone)]
struct Entry {
    load: Load,
    /// `join.isPending`
    joining: bool,
    /// a private server recorded a request instead of a membership
    requested: bool,
    /// "Show details" was pressed
    whole: bool,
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
        whole: false,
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
    let base = state.read(cx).config.as_ref().and_then(|c| c.files_url());
    let code = code.to_owned();
    cx.spawn(async move |cx| {
        let key = code.clone();
        let result = crate::runtime::run(async move { api.invite_seen(&key).await }).await;
        let load = match result {
            Ok(Ok(v)) => {
                let id = v
                    .get("server_id")
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_owned);
                Load::Ready(Rc::new(
                    match (id, Profile::of_invite(&v, base.as_deref())) {
                        (Some(id), Some(card)) => Lead::Server { id, card },
                        _ => Lead::Other,
                    },
                ))
            }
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

/// At most this many cards under one message
const CARDS: usize = 5;

/// The codes of our invite links in a message, each once, in their order: a
/// card stands under the text for each. Not for links in code, behind a
/// spoiler or in `<…>`, which asks for no card.
pub fn message_invite_codes(content: &str) -> Vec<String> {
    if !content.contains("://") {
        return Vec::new();
    }
    let mut codes: Vec<String> = Vec::new();
    for word in open_text(content).into_iter().flat_map(words_of) {
        let Some(code) = url::Url::parse(word)
            .ok()
            .as_ref()
            .and_then(crate::ui::modals::misc::own_invite_code)
        else {
            continue;
        };
        if !codes.contains(&code) {
            codes.push(code);
        }
        if codes.len() == CARDS {
            return codes;
        }
    }
    codes
}

/// What of a message may have a card: nothing in code or behind a spoiler.
pub fn open_text(content: &str) -> Vec<&str> {
    // the pieces outside a pair of marks: every second one is inside, but
    // for the last after a mark that is never closed
    fn outside<'a>(text: &'a str, mark: &str) -> Vec<&'a str> {
        let all: Vec<&str> = text.split(mark).collect();
        let n = all.len();
        all.into_iter()
            .enumerate()
            .filter(|(i, _)| i % 2 == 0 || i + 1 == n)
            .map(|(_, s)| s)
            .collect()
    }
    outside(content, "```")
        .into_iter()
        .flat_map(|s| outside(s, "`"))
        .flat_map(|s| outside(s, "||"))
        .collect()
}

/// The words of a text without the marks around them (an address among them
/// stands alone; one in `<…>` keeps them and asks for no card).
pub fn words_of(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| c.is_whitespace() || matches!(c, '(' | ')' | '[' | ']' | '"' | '«' | '»'))
        .map(|w| {
            w.trim_end_matches(['.', ',', '!', '?', ';', ':', '،', '؛', '؟', '*', '_', '~'])
                .trim_start_matches(['*', '_', '~'])
        })
}

/// The invitations of a message, one card under the other, on the side
/// messages start on. None when it carries none.
pub fn cards(
    state: &Entity<AppState>,
    content: &str,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    let codes = message_invite_codes(content);
    if codes.is_empty() {
        return None;
    }
    let cards: Vec<AnyElement> = codes
        .iter()
        .map(|code| render(state, code, window, cx))
        .collect();
    Some(
        v_flex()
            .w_full()
            .min_w_0()
            .gap(px(8.))
            .my(px(4.))
            .items_on_start()
            .children(cards)
            .into_any_element(),
    )
}

/// Width of the card: the server card's own
const WIDTH: f32 = 320.;

/// The card for `code` (`Invite.tsx`): loading, invalid, a server to join
/// (or one you are in, or a request sent), or another kind of invite.
pub fn render(
    state: &Entity<AppState>,
    code: &str,
    _window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let p = colors(cx);
    let e = entry(state, code, cx);
    let id = |part: &str| SharedString::from(format!("invite-card-{part}-{code}"));
    let bg = frame::box_bg();

    let shell = || {
        v_flex()
            .relative()
            .w_full()
            .max_w(px(WIDTH))
            .overflow_hidden()
            .rounded(px(frame::BOX_RADIUS))
            .bg(bg)
            .border_1()
            .border_color(frame::box_border())
            .text_color(p.fg_primary)
    };
    // a card that has only words to say
    let words = |title: String, text: String, button: Option<AnyElement>| {
        shell()
            .p(px(16.))
            .gap(px(4.))
            .child(
                crate::ui::kit::start(div())
                    .w_full()
                    .text_size(px(16.))
                    .line_height(px(22.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(crate::ui::dir_text::says(title)),
            )
            .child(
                crate::ui::kit::start(div())
                    .w_full()
                    .text_size(px(13.))
                    .line_height(px(18.))
                    .text_color(p.fg_secondary)
                    .child(crate::ui::dir_text::says(text)),
            )
            .children(button.map(|b| div().w_full().mt(px(10.)).child(b)))
            .into_any_element()
    };
    let wide = |b: Button| b.full_width().into_any_element();

    match &e.load {
        // the card's own shape, so that nothing below it moves far
        Load::Loading => {
            let bar = |w: f32, h: f32| {
                div()
                    .w(px(w))
                    .h(px(h))
                    .rounded(px(6.))
                    .bg(p.fg_primary.opacity(0.06))
            };
            shell()
                .child(div().w_full().h(px(112.)).bg(p.fg_primary.opacity(0.04)))
                .child(
                    div()
                        .absolute()
                        .top(px(68.))
                        .map(|d| {
                            if is_rtl() {
                                d.right(px(14.))
                            } else {
                                d.left(px(14.))
                            }
                        })
                        .p(px(5.))
                        .rounded(px(20.))
                        .bg(bg)
                        .child(
                            div()
                                .size(px(72.))
                                .rounded(px(22.))
                                .bg(p.fg_primary.opacity(0.06)),
                        ),
                )
                .child(
                    v_flex()
                        .w_full()
                        .pt(px(44.))
                        .px(px(16.))
                        .pb(px(16.))
                        .gap(px(8.))
                        .items_on_start()
                        .child(bar(150., 20.))
                        .child(bar(190., 14.))
                        .child(bar(90., 14.))
                        .child(
                            div()
                                .w_full()
                                .h(px(40.))
                                .mt(px(8.))
                                .rounded(px(10.))
                                .bg(p.fg_primary.opacity(0.06)),
                        ),
                )
                .into_any_element()
        }
        Load::Invalid => words(
            t("Invalid invite").into_owned(),
            t("This invite has expired or doesn't exist.").into_owned(),
            None,
        ),
        Load::Ready(lead) => match lead.as_ref() {
            Lead::Server { id: server, card } => {
                let member = state.read(cx).store.servers.contains_key(server);
                let button = if member {
                    let (st, sid) = (state.clone(), server.clone());
                    Button::new(id("open"))
                        .label(t("Go to server").into_owned())
                        .on_click(move |_, _, cx| st.update(cx, |s, cx| s.open_server(&sid, cx)))
                } else if e.requested {
                    Button::new(id("requested"))
                        .label(t("Requested").into_owned())
                        .variant(ButtonVariant::Tonal)
                        .disabled(true)
                } else {
                    let (st, c) = (state.clone(), code.to_owned());
                    let label = if card.access == "Approval" {
                        t("Request to join")
                    } else {
                        t("Join")
                    };
                    Button::new(id("join"))
                        .label(label.into_owned())
                        .disabled(e.joining)
                        .on_click(move |_, window, cx| join(&st, &c, window, cx))
                };
                let more = card.has_more().then(|| {
                    let c = code.to_owned();
                    div()
                        .id(id("more"))
                        .mt(px(2.))
                        .text_size(px(13.))
                        .line_height(px(20.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.fg_primary)
                        .cursor_pointer()
                        .hover(|d| d.underline())
                        .on_click(move |_, _, cx| update_entry(cx, &c, |e| e.whole = !e.whole))
                        .child(crate::ui::dir_text::says_line(
                            if e.whole {
                                t("Hide details")
                            } else {
                                t("Show details")
                            }
                            .into_owned(),
                        ))
                        .into_any_element()
                });
                shell()
                    .children(crate::ui::profile::server_card::face(
                        &p,
                        card,
                        server,
                        bg,
                        frame::BOX_RADIUS - 1.,
                        e.whole,
                        more,
                        None,
                        wide(button),
                    ))
                    .into_any_element()
            }
            // an invite of another kind: the invite page shows it
            Lead::Other => {
                let (st, c) = (state.clone(), code.to_owned());
                let button = Button::new(id("other"))
                    .label(t("Open invite").into_owned())
                    .variant(ButtonVariant::Tonal)
                    .on_click(move |_, window, cx| {
                        crate::ui::modals::invite_preview(window, cx, &st, &c)
                    });
                words(
                    t("Invite link").into_owned(),
                    t("Open this invite to see where it leads.").into_owned(),
                    Some(wide(button)),
                )
            }
        },
    }
}

#[cfg(test)]
mod tests {
    use super::message_invite_codes as codes;

    #[test]
    fn every_invite_link_of_a_message_once() {
        assert_eq!(codes("https://zrzur.cc/lounge"), ["lounge"]);
        assert_eq!(
            codes("تعالوا: https://zrzur.cc/lounge، و https://app.zrzur.com/invite/AbCd1234."),
            ["lounge", "AbCd1234"]
        );
        assert_eq!(
            codes("https://zrzur.cc/lounge\nhttps://zrzur.cc/lounge"),
            ["lounge"]
        );
        assert_eq!(codes("[join us](https://zrzur.cc/lounge)"), ["lounge"]);
        // one mark alone closes nothing
        assert_eq!(codes("it`s https://zrzur.cc/lounge"), ["lounge"]);
    }

    #[test]
    fn no_card_where_none_was_asked_for() {
        for text in [
            "<https://zrzur.cc/lounge>",
            "`https://zrzur.cc/lounge`",
            "```\nhttps://zrzur.cc/lounge\n```",
            "||https://zrzur.cc/lounge||",
            "https://example.com/lounge",
            "https://zrzur.cc.example.com/lounge",
            "lounge",
            "",
        ] {
            assert!(codes(text).is_empty(), "{text}");
        }
    }
}

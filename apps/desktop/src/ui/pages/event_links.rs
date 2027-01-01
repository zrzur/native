//! (lane pages) Links to events, ported from `src/interface/events`:
//!
//! | web                                         | here                        |
//! |---------------------------------------------|-----------------------------|
//! | `ownLink.ts` `parseOwnLink` (kind `event`)  | [`own_event_link`]          |
//! | `EventLinkCard.tsx` `EventLinkCard`         | [`event_link_card`]         |
//! | `EventLinkPage.tsx` `EventLinkPage` (`/e/<name>-<code>`) | [`LinkPage`] (`Route::EventLink`) |
//! | `EventLinkPage.tsx` `EventInvitationPage` (`/e/join/<code>`) | [`LinkPage`] (`Route::EventInvitation`) |
//! | `Ticket.tsx` `TicketStub`                   | [`ticket_stub`]             |
//!
//! Routes: `GET /invites/event/:path` (what a share link leads to),
//! `POST /invites/event/:code` (accept an invitation), `GET /servers/:s/events/:e`.

use std::collections::HashMap;

use gpui::{
    AnyElement, App, AppContext, Context, Entity, FontWeight, InteractiveElement, IntoElement,
    ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Window, div,
    prelude::FluentBuilder, px,
};
use gpui_component::{Icon, v_flex};
use gpui_kit_assets::IconName as L;
use serde_json::Value;
use url::Url;
use zrzur_core::routes_core::EventAction;
use zrzur_i18n::{t, t_args, t_ctx};

use super::super::home_kit::{self as kit, tok};
use super::super::settings::parts::{self, Variant};
use super::events::{self, js};
use crate::state::{AppState, Route};
use crate::ui::kit::hrow;

/// Where an event link points (`OwnLink` of kind `event`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EventLink {
    pub server: Option<String>,
    pub id: Option<String>,
    pub share: Option<String>,
}

fn plain_host(host: &str) -> String {
    host.to_ascii_lowercase()
        .trim_end_matches('.')
        .trim_start_matches("www.")
        .to_owned()
}

fn hosts_of(origins: &[String]) -> Vec<String> {
    origins
        .iter()
        .filter_map(|o| Url::parse(o).ok())
        .filter_map(|u| u.host_str().map(plain_host))
        .collect()
}

/// A ULID (`RE_BOT_ID`).
fn is_ulid(s: &str) -> bool {
    s.len() == 26
        && s.chars().all(|c| {
            c.is_ascii_digit() || (c.is_ascii_uppercase() && !matches!(c, 'I' | 'L' | 'O' | 'U'))
        })
}

/// `isSharePath`: `name-code` or `code`, the code 8 letters of the
/// share alphabet, at most 60 long.
pub fn is_share_path(path: &str) -> bool {
    let code = path.rsplit('-').next().unwrap_or("");
    path.chars().count() <= 60
        && code.len() == 8
        && code
            .chars()
            .all(|c| "23456789bcdfghjkmnpqrstvwxyz".contains(c))
}

/// `isInvitationCode`: 16 letters of the same alphabet.
pub fn is_invitation_code(code: &str) -> bool {
    code.len() == 16
        && code
            .chars()
            .all(|c| "23456789bcdfghjkmnpqrstvwxyz".contains(c))
}

fn decode(raw: &str) -> Option<String> {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = std::str::from_utf8(bytes.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// `parseOwnLink` for events: `/server/{id}/events/{id}` on an app origin,
/// or a share link `/e/<name>-<code>` on the short or an app origin.
/// Lookalike hosts stay normal links.
pub fn own_event_link(url: &Url) -> Option<EventLink> {
    if !matches!(url.scheme(), "https" | "http")
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    let host = plain_host(url.host_str()?);
    let segments: Vec<&str> = url.path().split('/').filter(|s| !s.is_empty()).collect();
    let trailing = url.path().ends_with('/') && url.path() != "/";
    let short = hosts_of(&[
        "https://zrzur.cc".to_owned(),
        crate::ui::modals::invite_origin(),
    ]);
    let app = hosts_of(&[
        "https://app.zrzur.com".to_owned(),
        "https://beta.zrzur.com".to_owned(),
        crate::ui::modals::app_origin(),
    ]);
    let share = |raw: &str| {
        decode(raw).filter(|s| is_share_path(s)).map(|s| EventLink {
            server: None,
            id: None,
            share: Some(s),
        })
    };
    if short.contains(&host) && segments.len() == 2 && segments[0] == "e" && !trailing {
        if let Some(l) = share(segments[1]) {
            return Some(l);
        }
    }
    // (fixP) the place form on the short domain too (zrzur.cc/server/…/events/…)
    if short.contains(&host)
        && segments.len() == 4
        && segments[0] == "server"
        && segments[2] == "events"
        && is_ulid(segments[1])
        && is_ulid(segments[3])
    {
        return Some(EventLink {
            server: Some(segments[1].to_owned()),
            id: Some(segments[3].to_owned()),
            share: None,
        });
    }
    if !app.contains(&host) {
        return None;
    }
    let mut rest = &segments[..];
    if rest.first() == Some(&"i") {
        let prefixed = rest.get(1).map(|h| plain_host(h)).unwrap_or_default();
        if prefixed != host && !app.contains(&prefixed) {
            return None;
        }
        rest = &rest[2.min(rest.len())..];
    }
    if rest.len() == 4
        && rest[0] == "server"
        && rest[2] == "events"
        && is_ulid(rest[1])
        && is_ulid(rest[3])
    {
        return Some(EventLink {
            server: Some(rest[1].to_owned()),
            id: Some(rest[3].to_owned()),
            share: None,
        });
    }
    if rest.len() == 2 && rest[0] == "e" {
        return share(rest[1]);
    }
    None
}

/// Opens what an event link points at in the app.
pub fn open_event_link(state: &Entity<AppState>, link: &EventLink, cx: &mut App) {
    let route = match (&link.server, &link.id, &link.share) {
        (Some(s), Some(e), _) => Route::ServerEvents {
            server: s.clone(),
            event: Some(e.clone()),
        },
        (_, _, Some(share)) => Route::EventLink {
            path: share.clone(),
        },
        _ => return,
    };
    state.update(cx, |s, cx| s.navigate(route, cx));
}

// ------------------------------------------------------------- previews

/// `Shown`: what a card shows, from the event or from its share link.
#[derive(Clone, Debug)]
struct Shown {
    title: String,
    starts_at: Value,
    status: String,
    server_name: Option<String>,
    place: Option<String>,
    /// where View event leads
    target: Option<(String, String)>,
    /// the event (or the link preview) for the day and the times
    raw: Value,
}

enum Load {
    Loading,
    Done(Shown),
    Missing,
}

/// The previews of share links asked for (`useQuery` per link).
#[derive(Default)]
pub struct LinkPreviews {
    previews: HashMap<String, Load>,
}

struct Shared(Entity<LinkPreviews>);
impl gpui::Global for Shared {}

fn previews(cx: &mut App) -> Entity<LinkPreviews> {
    if let Some(s) = cx.try_global::<Shared>() {
        return s.0.clone();
    }
    let e = cx.new(|_| LinkPreviews::default());
    cx.set_global(Shared(e.clone()));
    e
}

fn from_event(s: &AppState, v: &Value) -> Shown {
    let server = js(v, "server").unwrap_or_default().to_owned();
    let server_name = s.store.servers.get(&server).map(|sv| sv.name.clone());
    let place = if events::place_type(v) == "External" {
        v.get("place")
            .and_then(|p| js(p, "location"))
            .map(str::to_owned)
    } else {
        events::place_channel(v)
            .map(|c| crate::ui::chat::channel_name(s, c))
            .filter(|n| !n.is_empty())
    };
    Shown {
        title: js(v, "title").unwrap_or_default().to_owned(),
        starts_at: v.get("starts_at").cloned().unwrap_or(Value::Null),
        status: events::status(v).to_owned(),
        server_name,
        place,
        target: Some((server, js(v, "_id").unwrap_or_default().to_owned())),
        raw: v.clone(),
    }
}

fn from_preview(p: &Value) -> Shown {
    let target = match (js(p, "server"), js(p, "event")) {
        (Some(s), Some(e)) => Some((s.to_owned(), e.to_owned())),
        _ => None,
    };
    Shown {
        title: js(p, "title").unwrap_or_default().to_owned(),
        starts_at: p.get("starts_at").cloned().unwrap_or(Value::Null),
        status: js(p, "status").unwrap_or_default().to_owned(),
        server_name: js(p, "server_name").map(str::to_owned),
        place: None,
        target,
        raw: p.clone(),
    }
}

fn key_of(link: &EventLink) -> String {
    match (&link.server, &link.id, &link.share) {
        (Some(s), Some(e), _) => format!("{s}/{e}"),
        (_, _, Some(sh)) => format!("e/{sh}"),
        _ => String::new(),
    }
}

/// Asks the server once for what a link shows.
fn ensure_preview(state: &Entity<AppState>, link: &EventLink, cx: &mut App) {
    let key = key_of(link);
    let cache = previews(cx);
    if cache.read(cx).previews.contains_key(&key) {
        return;
    }
    cache.update(cx, |c, _| {
        c.previews.insert(key.clone(), Load::Loading);
    });
    let Some(api) = state.read(cx).api.clone() else {
        return;
    };
    // (lane core) the event itself, or the share link's event
    let which = match (&link.server, &link.id, &link.share) {
        (Some(s), Some(e), _) => (Some((s.clone(), e.clone())), String::new()),
        (_, _, Some(sh)) => (None, sh.clone()),
        _ => return,
    };
    let by_event = link.id.is_some();
    let st = state.clone();
    cx.spawn(async move |cx: &mut gpui::AsyncApp| {
        let r = crate::runtime::run(async move {
            match which {
                (Some((s, e)), _) => api.server_event(&s, &e).await,
                (None, share) => api.event_invite(&share).await,
            }
        })
        .await;
        let _ = cx.update(|cx| {
            let load = match r {
                Ok(Ok(v)) if by_event => {
                    // a `ServerEventResponse` or the event itself: keep it in the store
                    let store = events::shared_store(cx);
                    let event = v.get("event").cloned().unwrap_or(v.clone());
                    store.update(cx, |s, cx| {
                        if v.get("event").is_some() {
                            s.put_response(&v);
                        } else {
                            s.put(v.clone(), None, None);
                        }
                        cx.notify();
                    });
                    Load::Done(from_event(st.read(cx), &event))
                }
                Ok(Ok(v)) => Load::Done(from_preview(&v)),
                _ => Load::Missing,
            };
            cache.update(cx, |c, cx| {
                c.previews.insert(key, load);
                cx.notify();
            });
            // (fixP) a card in a chat message draws again with what came
            cx.refresh_windows();
        });
    })
    .detach();
}

/// `EventLinkCard`: for a chat message that is nothing but an event link:
/// the day, the title, when and where, and View event. A link to an event
/// you can't see says so, never anything about the event. The caller
/// observes [`previews_entity`] (or just redraws) to see a load finish.
pub fn event_link_card(state: &Entity<AppState>, link: &EventLink, cx: &mut App) -> AnyElement {
    // an event the app already knows shows as it is now
    let kept = link
        .id
        .as_ref()
        .and_then(|id| events::shared_store(cx).read(cx).get(id).cloned());
    let shown = match kept {
        Some(v) => Some(from_event(state.read(cx), &v)),
        None => {
            ensure_preview(state, link, cx);
            match previews(cx).read(cx).previews.get(&key_of(link)) {
                Some(Load::Done(s)) => Some(s.clone()),
                Some(Load::Missing) => {
                    return card_base()
                        .child(line(t("This event is not there any more, or you can't see where it takes place.").into_owned()))
                        .into_any_element();
                }
                _ => None,
            }
        }
    };
    let Some(ev) = shown else {
        return card_base()
            .child(line(t("Loading…").into_owned()))
            .into_any_element();
    };
    full_card(state, link, &ev, cx)
}

/// How wide an event's card is, and how high its picture.
const CARD_W: f32 = 432.;
const COVER_H: f32 = 164.;
/// The corners of the cards in a message (embeds, a bot's card, this one).
const CARD_RADIUS: f32 = 8.;

/// The card itself (Maher, 2026-12-31: like the event card people know): the
/// picture on top, then when it is and how many are interested, the title,
/// a few lines about it, and the server, the place and the answer.
fn full_card(state: &Entity<AppState>, link: &EventLink, ev: &Shown, cx: &mut App) -> AnyElement {
    let button = card_button(state, link, ev, cx);
    let p = crate::ui::colors(cx);
    let s = state.read(cx);
    let v = &ev.raw;
    let over = ev.status == "Completed" || ev.status == "Cancelled";
    let (when, ink) = match ev.status.as_str() {
        "Active" => (t("Happening now").into_owned(), tok::success()),
        "Cancelled" => (
            t("This event was called off.").into_owned(),
            tok::fg_muted(),
        ),
        "Completed" => (t("Ended").into_owned(), tok::fg_muted()),
        _ => (card_when(v), tok::fg_primary()),
    };
    // what only the event itself says (a share link's preview does not)
    let interested = v.get("interested_count").and_then(Value::as_u64);
    let creator = js(v, "creator").map(|c| crate::ui::avatar::user_avatar(s, c, js(v, "server")));
    let about = js(v, "description")
        .map(crate::ui::discover_parts::plain_description)
        .filter(|d| !d.trim().is_empty());
    let server_icon = ev
        .target
        .as_ref()
        .and_then(|(id, _)| s.store.servers.get(id))
        .and_then(|sv| sv.icon.as_ref())
        .and_then(|f| crate::ui::avatar::file_url(s, f));
    let cover = v
        .get("cover")
        .is_some_and(|c| !c.is_null())
        .then(|| super::event_side::event_cover(s, v, CARD_RADIUS - 1.));
    let server_name = ev.server_name.clone().unwrap_or_default();
    let place = ev.place.clone().filter(|n| !n.is_empty());
    let place_icon = match events::place_type(v) {
        "Voice" => L::Volume2,
        "Text" => L::Hash,
        _ => L::Globe,
    };

    let head = hrow()
        .w_full()
        .gap(px(8.))
        .items_center()
        .child(
            Icon::new(L::Calendar)
                .size(px(18.))
                .flex_none()
                .text_color(if over { tok::fg_muted() } else { tok::accent() }),
        )
        .child(
            kit::start(div())
                .flex_1()
                .min_w_0()
                .truncate()
                .text_size(px(14.))
                .line_height(px(20.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(ink)
                .child(when),
        )
        .children(creator.map(|url| crate::ui::avatar::avatar(url, 20., &p, None)))
        .when_some(interested, |d, n| {
            d.child(
                hrow()
                    .flex_none()
                    .h(px(20.))
                    .px(px(8.))
                    .gap(px(4.))
                    .items_center()
                    .rounded(px(6.))
                    .bg(tok::bg_input())
                    .text_size(px(12.))
                    .line_height(px(16.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(tok::fg_primary())
                    .child(
                        Icon::new(L::Users)
                            .size(px(12.))
                            .text_color(tok::fg_secondary()),
                    )
                    .child(n.to_string()),
            )
        });
    let foot = hrow()
        .w_full()
        .gap(px(12.))
        .items_center()
        .child(crate::ui::frame::server_icon(
            server_icon,
            &server_name,
            40.,
        ))
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap(px(2.))
                .child(
                    kit::start(div())
                        .w_full()
                        .truncate()
                        .text_size(px(14.))
                        .line_height(px(18.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(tok::fg_primary())
                        .child(server_name.clone()),
                )
                .when_some(place, |d, name| {
                    d.child(
                        hrow()
                            .w_full()
                            .min_w_0()
                            .gap(px(4.))
                            .items_center()
                            .child(
                                Icon::new(place_icon)
                                    .size(px(12.))
                                    .flex_none()
                                    .text_color(tok::fg_secondary()),
                            )
                            .child(
                                kit::start(div())
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(12.))
                                    .line_height(px(16.))
                                    .text_color(tok::fg_secondary())
                                    .child(name),
                            ),
                    )
                }),
        )
        .child(button);

    let st = state.clone();
    let route = card_route(link, ev);
    v_flex()
        .id(SharedString::from(format!(
            "event-link-card-{}",
            key_of(link)
        )))
        .w_full()
        .max_w(px(CARD_W))
        .my(px(4.))
        .rounded(px(CARD_RADIUS))
        .bg(tok::box_bg())
        .border_1()
        .border_color(tok::card_border())
        .cursor_pointer()
        .hover(|s| s.border_color(tok::border_strong()))
        .on_click(move |_, _, cx| {
            if let Some(route) = route.clone() {
                st.update(cx, |s, cx| s.navigate(route, cx));
            }
        })
        // the picture has the card's upper corners itself (GPUI clips children
        // to a rectangle); its lower ones lie below the cut
        .when_some(cover, |d, el| {
            d.child(
                div()
                    .w_full()
                    .h(px(COVER_H))
                    .overflow_hidden()
                    .border_b_1()
                    .border_color(tok::card_border())
                    .child(
                        div()
                            .w_full()
                            .h(px(COVER_H + CARD_RADIUS))
                            .flex_none()
                            .child(el),
                    ),
            )
        })
        .child(
            v_flex()
                .w_full()
                .p(px(16.))
                .gap(px(12.))
                .child(head)
                .child(
                    v_flex()
                        .w_full()
                        .gap(px(6.))
                        .child(
                            kit::auto_dir(&ev.title)
                                .w_full()
                                .text_size(px(20.))
                                .line_height(px(26.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(tok::header_primary()),
                        )
                        .when_some(about, |d, words| {
                            d.child(
                                kit::start(div())
                                    .w_full()
                                    .text_size(px(14.))
                                    .line_height(px(20.))
                                    .text_color(tok::fg_secondary())
                                    .text_ellipsis()
                                    .line_clamp(3)
                                    .child(words),
                            )
                        }),
                )
                .child(foot),
        )
        .into_any_element()
}

/// Where the card leads: the event, or the share link's page.
fn card_route(link: &EventLink, ev: &Shown) -> Option<Route> {
    match (&ev.target, &link.share) {
        (Some((s, e)), _) => Some(Route::ServerEvents {
            server: s.clone(),
            event: Some(e.clone()),
        }),
        (None, Some(sh)) => Some(Route::EventLink { path: sh.clone() }),
        _ => None,
    }
}

/// "Today, 23:00", "Tomorrow, 9:00", else the day and the time.
fn card_when(v: &Value) -> String {
    let start = events::starts_ms(v);
    let (day, today) = (
        events::local(start).date_naive(),
        events::local(events::now_ms()).date_naive(),
    );
    let time = events::fmt(start, "%H:%M");
    if day == today {
        t_args("Today, {time}", &[("time", kit::s(time))])
    } else if Some(day) == today.succ_opt() {
        t_args("Tomorrow, {time}", &[("time", kit::s(time))])
    } else {
        events::event_when(v)
    }
}

/// The card's button: say (or take back) that you are interested while the
/// event is still to come; else open it.
fn card_button(state: &Entity<AppState>, link: &EventLink, ev: &Shown, cx: &mut App) -> AnyElement {
    let p = crate::ui::colors(cx);
    let id = |part: &str| SharedString::from(format!("event-link-{part}-{}", key_of(link)));
    if let (Some((server, event)), "Scheduled") = (&ev.target, ev.status.as_str()) {
        let mine = events::shared_store(cx)
            .read(cx)
            .answer_of(event)
            .map(|a| a.answer.clone());
        let on = matches!(mine.as_deref(), Some("Going" | "Maybe"));
        let label = if mine.as_deref() == Some("Going") {
            t_ctx("event answer", "Going")
        } else {
            t("Interested")
        };
        let (st, server, event) = (state.clone(), server.clone(), event.clone());
        return parts::icon_button(
            &p,
            id("answer"),
            L::Bell,
            label.into_owned(),
            if on { Variant::Filled } else { Variant::Tonal },
        )
        .flex_none()
        .on_click(move |_, _, cx| {
            cx.stop_propagation();
            set_interested(&st, server.clone(), event.clone(), !on, cx);
        })
        .into_any_element();
    }
    let (st, route) = (state.clone(), card_route(link, ev));
    parts::button(
        &p,
        id("view"),
        t("View event").into_owned(),
        if ev.status == "Active" {
            Variant::Filled
        } else {
            Variant::Tonal
        },
    )
    .flex_none()
    .on_click(move |_, _, cx| {
        cx.stop_propagation();
        if let Some(route) = route.clone() {
            st.update(cx, |s, cx| s.navigate(route, cx));
        }
    })
    .into_any_element()
}

/// The answer shows at once and goes back when the server refuses it.
fn set_interested(state: &Entity<AppState>, server: String, event: String, on: bool, cx: &mut App) {
    let Some(api) = state.read(cx).api.clone() else {
        return;
    };
    let store = events::shared_store(cx);
    let before = store.read(cx).answer_of(&event).cloned();
    store.update(cx, |s, cx| {
        s.set_answer(
            &event,
            on.then(|| events::Rsvp {
                answer: "Maybe".to_owned(),
                ..Default::default()
            }),
        );
        cx.notify();
    });
    cx.refresh_windows();
    let state = state.clone();
    cx.spawn(async move |cx: &mut gpui::AsyncApp| {
        let id = event.clone();
        let result = crate::runtime::run(async move {
            let action = if on {
                EventAction::Answer("Maybe".to_owned())
            } else {
                EventAction::Unanswer
            };
            api.event_action(&server, &id, &action).await
        })
        .await;
        let _ = cx.update(|cx| {
            let problem = match result {
                Ok(Ok(v)) => {
                    store.update(cx, |s, cx| {
                        if v.get("event").is_some() {
                            s.put_response(&v);
                        } else if v.get("_id").is_some() {
                            s.put(v, None, None);
                        }
                        cx.notify();
                    });
                    None
                }
                Ok(Err(e)) => Some(crate::ui::modals::error_message(&e)),
                Err(e) => Some(e.to_string()),
            };
            if let Some(words) = problem {
                store.update(cx, |s, cx| {
                    s.set_answer(&event, before);
                    cx.notify();
                });
                state.update(cx, |s, cx| s.show_error(words, cx));
            }
            cx.refresh_windows();
        });
    })
    .detach();
}

/// The previews' entity, to observe from a view that draws cards.
pub fn previews_entity(cx: &mut App) -> Entity<LinkPreviews> {
    previews(cx)
}

fn card_base() -> gpui::Div {
    hrow()
        .flex_wrap()
        .items_center()
        .gap(px(12.))
        .max_w(px(420.))
        .min_h(px(72.))
        .my(px(4.))
        .py(px(12.))
        .px(px(16.))
        .rounded(px(crate::ui::kit::shape::card()))
        .bg(tok::box_bg())
        .border_1()
        .border_color(tok::card_border())
}

fn line(text: String) -> gpui::Div {
    line_el(div().child(text).into_any_element())
}

fn line_el(e: AnyElement) -> gpui::Div {
    div()
        .text_size(px(13.))
        .line_height(px(18.))
        .text_color(tok::fg_muted())
        .overflow_hidden()
        .text_ellipsis()
        .whitespace_nowrap()
        .child(e)
}

// ----------------------------------------------------------- the pages

/// `TicketStub`: the weekday, the day in big, the month; dashed edge.
pub fn ticket_stub(v: &Value, quiet: bool) -> AnyElement {
    let ms = events::starts_ms(v);
    let (day, month) = events::event_day(v);
    v_flex()
        .flex_none()
        .w(px(96.))
        .items_center()
        .justify_center()
        .gap(px(2.))
        .py(px(12.))
        .px(px(8.))
        .when(!crate::ui::is_rtl(), |d| d.border_r_2())
        .when(crate::ui::is_rtl(), |d| d.border_l_2())
        .border_dashed()
        .border_color(tok::border_strong())
        .child(
            div()
                .text_size(px(13.))
                .line_height(px(18.))
                .text_color(tok::fg_secondary())
                .child(events::fmt(ms, "%a")),
        )
        .child(
            div()
                .text_size(px(28.))
                .line_height(px(36.))
                .font_weight(FontWeight::BOLD)
                .text_color(if quiet {
                    tok::fg_secondary()
                } else {
                    tok::header_primary()
                })
                .child(day),
        )
        .child(
            div()
                .text_size(px(13.))
                .line_height(px(18.))
                .text_color(tok::fg_secondary())
                .child(month),
        )
        .into_any_element()
}

#[derive(Clone, PartialEq, Eq)]
enum Problem {
    Member,
    Gone,
}

/// `EventLinkPage` and `EventInvitationPage`.
pub struct LinkPage {
    state: Entity<AppState>,
    /// the share path or invitation code the page was loaded for
    asked: Option<String>,
    preview: Option<Value>,
    missing: bool,
    problem: Option<Problem>,
    busy: bool,
}

impl LinkPage {
    pub fn new(state: Entity<AppState>, _window: &mut Window, _cx: &mut Context<Self>) -> Self {
        Self {
            state,
            asked: None,
            preview: None,
            missing: false,
            problem: None,
            busy: false,
        }
    }

    fn load_share(&mut self, path: String, cx: &mut Context<Self>) {
        self.preview = None;
        self.missing = false;
        if !is_share_path(&path) {
            self.missing = true;
            return;
        }
        kit::load(
            &self.state,
            cx,
            move |api| async move { api.event_invite(&path).await },
            |this: &mut Self, r, cx| {
                match r {
                    // a member goes straight to the event
                    Ok(found)
                        if js(&found, "server").is_some() && js(&found, "event").is_some() =>
                    {
                        let route = Route::ServerEvents {
                            server: js(&found, "server").unwrap_or_default().to_owned(),
                            event: js(&found, "event").map(str::to_owned),
                        };
                        let st = this.state.clone();
                        cx.defer(move |cx| st.update(cx, |s, cx| s.navigate(route, cx)));
                    }
                    Ok(found) => this.preview = Some(found),
                    Err(_) => this.missing = true,
                }
                cx.notify();
            },
        );
    }

    fn accept(&mut self, code: String, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        let Some(api) = self.state.read(cx).api.clone() else {
            return;
        };
        cx.spawn(
            async move |this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
                let r = crate::runtime::run(async move { api.use_event_invite(&code).await }).await;
                let _ = this.update(cx, |this, cx| {
                    this.busy = false;
                    match r {
                        Ok(Ok(found)) => {
                            let route = Route::ServerEvents {
                                server: js(&found, "server").unwrap_or_default().to_owned(),
                                event: js(&found, "event").map(str::to_owned),
                            };
                            this.state.update(cx, |s, cx| s.navigate(route, cx));
                        }
                        Ok(Err(e)) if e.kind().as_deref() == Some("InvalidOperation") => {
                            this.problem = Some(Problem::Member)
                        }
                        _ => this.problem = Some(Problem::Gone),
                    }
                    cx.notify();
                });
            },
        )
        .detach();
    }
}

fn open_zrzur(p: &crate::theme::Palette, state: &Entity<AppState>) -> AnyElement {
    let st = state.clone();
    parts::button(
        p,
        "event-link-open",
        t("Open Zrzur").into_owned(),
        Variant::Filled,
    )
    .on_click(move |_, _, cx| st.update(cx, |s, cx| s.navigate(Route::Home, cx)))
    .into_any_element()
}

fn empty(title: String, note: String) -> gpui::Div {
    v_flex()
        .items_center()
        .gap(px(8.))
        .text_center()
        .text_color(tok::fg_secondary())
        .child(kit::icon("calendar", 32., tok::fg_secondary()))
        .child(
            div()
                .text_size(px(20.))
                .line_height(px(28.))
                .font_weight(FontWeight::BOLD)
                .text_color(tok::header_primary())
                .child(title),
        )
        .child(div().text_size(px(13.)).line_height(px(20.)).child(note))
}

impl Render for LinkPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = crate::ui::colors(cx);
        let route = crate::ui::tabs::route_for(cx.entity_id(), self.state.read(cx));
        let content: AnyElement = match route {
            Route::EventLink { path } => {
                if self.asked.as_deref() != Some(path.as_str()) {
                    self.asked = Some(path.clone());
                    self.load_share(path, cx);
                }
                if let Some(pv) = &self.preview {
                    let status = js(pv, "status").unwrap_or_default();
                    let quiet = status == "Cancelled" || status == "Completed";
                    let mut body = v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap(px(6.))
                        .py(px(20.))
                        .px(px(24.))
                        .child(
                            div()
                                .text_size(px(13.))
                                .line_height(px(18.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(tok::fg_secondary())
                                .child(js(pv, "server_name").unwrap_or_default().to_owned()),
                        )
                        .child(
                            kit::auto_dir(js(pv, "title").unwrap_or_default())
                                .text_size(px(22.))
                                .line_height(px(30.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(tok::header_primary()),
                        )
                        .child(
                            hrow()
                                .gap(px(8.))
                                .items_center()
                                .text_size(px(15.))
                                .line_height(px(22.))
                                .text_color(tok::fg_secondary())
                                .child(kit::icon("calendar", 16., tok::fg_secondary()))
                                .child(events::event_when(pv)),
                        );
                    if status == "Cancelled" {
                        body = body.child(
                            div()
                                .text_size(px(15.))
                                .text_color(tok::warning())
                                .child(t("This event was called off.").into_owned()),
                        );
                    }
                    if status == "Completed" {
                        body = body.child(
                            div()
                                .text_size(px(15.))
                                .text_color(tok::warning())
                                .child(t("This event is over").into_owned()),
                        );
                    }
                    v_flex()
                        .gap(px(16.))
                        .child(
                            hrow()
                                .items_stretch()
                                .rounded(px(14.))
                                .bg(tok::box_bg())
                                .border_1()
                                .border_color(tok::card_border())
                                .overflow_hidden()
                                .child(ticket_stub(pv, quiet))
                                .child(body),
                        )
                        .child(
                            div()
                                .text_size(px(13.))
                                .line_height(px(20.))
                                .text_color(tok::fg_secondary())
                                .child(crate::ui::dir_text::says(t(
                                    "Members of the server see the whole event and can answer it.",
                                ))),
                        )
                        .child(hrow().justify_center().child(open_zrzur(&p, &self.state)))
                        .into_any_element()
                } else if self.missing {
                    v_flex()
                        .gap(px(16.))
                        .child(empty(
                            t("This link does not open an event").into_owned(),
                            t("It may have been removed, or the event is only for the members of its server.").into_owned(),
                        ))
                        .child(hrow().justify_center().child(open_zrzur(&p, &self.state)))
                        .into_any_element()
                } else {
                    div().into_any_element()
                }
            }
            Route::EventInvitation { code } => {
                if self.asked.as_deref() != Some(code.as_str()) {
                    self.asked = Some(code.clone());
                    self.problem = (!is_invitation_code(&code)).then_some(Problem::Gone);
                }
                match &self.problem {
                    None => {
                        let this = cx.entity().downgrade();
                        let st = self.state.clone();
                        let busy = self.busy;
                        v_flex()
                            .gap(px(16.))
                            .child(empty(
                                t("You were invited to an event").into_owned(),
                                t("Accept to join the people invited to it and open the event.")
                                    .into_owned(),
                            ))
                            .child(
                                hrow()
                                    .justify_center()
                                    .gap(px(8.))
                                    .child(
                                        parts::button(
                                            &p,
                                            "event-invitation-later",
                                            t("Not now").into_owned(),
                                            Variant::Text,
                                        )
                                        .on_click(
                                            move |_, _, cx| {
                                                st.update(cx, |s, cx| s.navigate(Route::Home, cx))
                                            },
                                        ),
                                    )
                                    .child(
                                        parts::button(
                                            &p,
                                            "event-invitation-accept",
                                            t("Accept invitation").into_owned(),
                                            Variant::Filled,
                                        )
                                        .when(busy, |d| d.opacity(0.5))
                                        .on_click(
                                            move |_, _, cx| {
                                                let code = code.clone();
                                                let _ = this.update(cx, |v, cx| v.accept(code, cx));
                                            },
                                        ),
                                    ),
                            )
                            .into_any_element()
                    }
                    Some(problem) => {
                        let (title, note) = if *problem == Problem::Member {
                            (
                                t("Join the server first"),
                                t(
                                    "This invitation is for the members of the event's server. Join it, then open the link again.",
                                ),
                            )
                        } else {
                            (
                                t("This invitation no longer works"),
                                t("It ran out or was taken away. Ask the organiser for a new one."),
                            )
                        };
                        v_flex()
                            .gap(px(16.))
                            .child(empty(title.into_owned(), note.into_owned()))
                            .child(hrow().justify_center().child(open_zrzur(&p, &self.state)))
                            .into_any_element()
                    }
                }
            }
            _ => div().into_any_element(),
        };
        super::page()
            .items_center()
            .justify_center()
            .child(
                v_flex()
                    .w_full()
                    .max_w(px(560.))
                    .py(px(24.))
                    .px(px(16.))
                    .gap(px(16.))
                    .child(content),
            )
            .when(false, |d| {
                d.child(t_ctx("scheduled events", "Now").into_owned())
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn share_paths() {
        assert!(is_share_path("game-night-bcdfghjk"));
        assert!(is_share_path("bcdfghjk"));
        assert!(!is_share_path("bcdfghj1"));
        assert!(!is_invitation_code("bcdfghjk"));
    }

    #[test]
    fn event_links() {
        let u = Url::parse("https://app.zrzur.com/server/01J0000000000000000000000A/events/01J0000000000000000000000B").unwrap();
        let l = own_event_link(&u).unwrap();
        assert_eq!(l.id.as_deref(), Some("01J0000000000000000000000B"));
        let u = Url::parse("https://zrzur.cc/e/night-bcdfghjk").unwrap();
        assert_eq!(
            own_event_link(&u).unwrap().share.as_deref(),
            Some("night-bcdfghjk")
        );
        assert!(
            own_event_link(&Url::parse("https://zrzur.cc.evil.com/e/bcdfghjk").unwrap()).is_none()
        );
    }
}

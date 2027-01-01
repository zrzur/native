//! The card a server tag opens (`profiles/ServerTagCard.tsx`, proposal
//! 0025): the banner (or a band in the tag's colour), a 72 px icon over its
//! edge, the name with its tag, who is online and how many members, since
//! when it exists, its description, link and Discover keywords, and the way
//! in across the card: Join, Request to join, Closed, or Open.
//!
//! One at a time, drawn above dialogs (the full profile is one), anchored at
//! the press. Esc or a press outside closes it.

use gpui::{
    AnyElement, App, AppContext, Context, Edges, Entity, FocusHandle, FontWeight,
    InteractiveElement, IntoElement, ObjectFit, ParentElement, Pixels, Point, Render, SharedString,
    StatefulInteractiveElement, Styled, StyledImage, Window, anchored, deferred, div, img,
    linear_color_stop, linear_gradient, prelude::FluentBuilder as _, px,
};
use gpui_component::v_flex;
use serde_json::Value;

use crate::state::AppState;
use crate::ui::settings::parts::{self, Variant};
use crate::ui::{api_call, arg, colors, is_rtl, menus::icons::icon, tf};
use zrzur_i18n::{t, t_ctx};

/// Where the card's button stands (`JoinState`)
#[derive(Clone, Copy, PartialEq, Debug)]
enum JoinState {
    Idle,
    Busy,
    Requested,
    Closed,
}

/// What the card offers (`cardAction`)
#[derive(Clone, Copy, PartialEq, Debug)]
enum Action {
    Open,
    Closed,
    Requested,
    Request,
    Join,
}

fn card_action(member: bool, access: &str, state: JoinState) -> Action {
    if member {
        return Action::Open;
    }
    if state == JoinState::Closed || access == "Locked" {
        return Action::Closed;
    }
    if state == JoinState::Requested {
        return Action::Requested;
    }
    if access == "Approval" {
        return Action::Request;
    }
    Action::Join
}

/// `GET /servers/:id/profile`, read defensively (server data)
#[derive(Clone, Default)]
pub(crate) struct Profile {
    pub(crate) name: String,
    icon: Option<String>,
    banner: Option<String>,
    pub(crate) description: Option<String>,
    pub(crate) members: Option<i64>,
    pub(crate) online: Option<i64>,
    link: Option<String>,
    pub(crate) tags: Vec<String>,
    pub(crate) access: String,
    tag: Option<crate::ui::settings::server::server_tag::Look>,
    member: bool,
}

/// `serverFileUrl`: `{media}/{tag}/{id}`; ids are kept to safe characters
fn file_url(base: Option<&str>, file: Option<&Value>, kind: &str) -> Option<String> {
    let file = file?;
    let (id, tag) = match file {
        Value::String(s) => (s.as_str(), kind),
        Value::Object(o) => (
            o.get("_id")?.as_str()?,
            o.get("tag").and_then(Value::as_str).unwrap_or(kind),
        ),
        _ => return None,
    };
    let safe = |s: &str| {
        !s.is_empty()
            && s.len() <= 128
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    };
    if !safe(id) || !safe(tag) {
        return None;
    }
    Some(format!("{}/{}/{}", base?.trim_end_matches('/'), tag, id))
}

impl Profile {
    fn read(v: &Value, base: Option<&str>) -> Option<Self> {
        let o = v.as_object()?;
        let text = |k: &str| {
            o.get(k)
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
        };
        let tag = o.get("tag").and_then(Value::as_object).and_then(|t| {
            Some(crate::ui::settings::server::server_tag::Look {
                tag: t.get("tag")?.as_str()?.to_owned(),
                badge: t
                    .get("badge")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                colour: t
                    .get("colour")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
            })
        });
        Some(Profile {
            name: text("name")?,
            icon: file_url(base, o.get("icon"), "icons"),
            banner: file_url(base, o.get("banner"), "banners"),
            description: text("description"),
            members: o.get("member_count").and_then(Value::as_i64),
            online: o.get("online_count").and_then(Value::as_i64),
            link: text("link").filter(|l| {
                l.chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
            }),
            tags: o
                .get("tags")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(Value::as_str)
                        .filter(|s| !s.trim().is_empty())
                        .take(12)
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default(),
            access: text("access").unwrap_or_default(),
            tag,
            member: o.get("member").and_then(Value::as_bool).unwrap_or(false),
        })
    }
}

impl Profile {
    /// The server an invitation leads to (`GET /invites/:code`): the same
    /// card, under the invitation's names
    pub(crate) fn of_invite(v: &Value, base: Option<&str>) -> Option<Self> {
        let get = |k: &str| v.get(k).cloned().unwrap_or(Value::Null);
        Self::read(
            &serde_json::json!({
                "name": get("server_name"),
                "icon": get("server_icon"),
                "banner": get("server_banner"),
                "description": get("server_description"),
                "member_count": get("member_count"),
                "online_count": get("online_count"),
                "tags": get("server_tags"),
                "access": get("server_access"),
                "tag": get("server_tag"),
            }),
            base,
        )
    }

    /// More to read than the card shows at first: a long description or keywords
    pub(crate) fn has_more(&self) -> bool {
        !self.tags.is_empty()
            || self
                .description
                .as_ref()
                .is_some_and(|d| d.trim().chars().count() > 110 || d.trim().lines().count() > 3)
    }
}

enum Load {
    Waiting,
    Hidden,
    Ready(Profile),
}

pub struct ServerCard {
    state: Entity<AppState>,
    server: String,
    load: Load,
    join: JoinState,
    error: Option<String>,
}

impl ServerCard {
    fn new(state: Entity<AppState>, server: String, cx: &mut Context<Self>) -> Self {
        let id = server.clone();
        api_call(
            &state,
            cx,
            move |api| async move { api.server_profile(&id).await },
            |this: &mut Self, r, cx| {
                let base = this
                    .state
                    .read(cx)
                    .config
                    .as_ref()
                    .and_then(|c| c.files_url());
                this.load = match r.ok().and_then(|v| Profile::read(&v, base.as_deref())) {
                    Some(p) => Load::Ready(p),
                    None => Load::Hidden,
                };
                cx.notify();
            },
        );
        ServerCard {
            state,
            server,
            load: Load::Waiting,
            join: JoinState::Idle,
            error: None,
        }
    }

    fn open(&self, cx: &mut Context<Self>) {
        let sid = self.server.clone();
        close(cx);
        super::card::close(cx);
        crate::ui::menus::close(cx);
        self.state.update(cx, |s, cx| s.open_server(&sid, cx));
    }

    fn join(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let _ = window;
        self.join = JoinState::Busy;
        self.error = None;
        cx.notify();
        let id = self.server.clone();
        api_call(
            &self.state,
            cx,
            move |api| async move { api.discover_join(&id).await },
            |this: &mut Self, r, cx| {
                match r {
                    Ok(v) if v.get("type").and_then(Value::as_str) == Some("JoinRequest") => {
                        this.join = JoinState::Requested
                    }
                    Ok(_) => {
                        this.join = JoinState::Idle;
                        this.open(cx);
                    }
                    Err(e) if e.contains("Locked") || e.contains("Banned") => {
                        this.join = JoinState::Closed
                    }
                    Err(e) => {
                        this.join = JoinState::Idle;
                        this.error = Some(e);
                    }
                }
                cx.notify();
            },
        );
    }
}

/// What stands on the card, under one another: the banner, the icon over its
/// edge, name, people, since when, description, keywords, the way in.
/// `whole`: the description in full (else its first three lines, fading out).
/// `more`: the switch between the two, in a message.
#[allow(clippy::too_many_arguments)]
pub(crate) fn face(
    p: &crate::ui::Palette,
    pr: &Profile,
    server: &str,
    bg: gpui::Hsla,
    top_radius: f32,
    whole: bool,
    more: Option<AnyElement>,
    error: Option<String>,
    button: AnyElement,
) -> [AnyElement; 3] {
    let rtl = is_rtl();
    let tone = pr
        .tag
        .as_ref()
        .and_then(|l| crate::ui::chat::css_colour(&l.colour))
        .unwrap_or(p.accent);
    let top = div()
        .relative()
        .h(px(112.))
        .flex_none()
        .w_full()
        // the box does not cut its children at the round corners
        .rounded_t(px(top_radius))
        .bg(linear_gradient(
            135.,
            linear_color_stop(mix(tone, bg, 0.55), 0.),
            linear_color_stop(mix(tone, bg, 0.18), 1.),
        ))
        .when_some(pr.banner.clone(), |d, u| {
            d.child(
                img(SharedString::from(crate::image_cache::fit_shown(
                    &u, 360., 112.,
                )))
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .rounded_t(px(top_radius))
                .object_fit(ObjectFit::Cover),
            )
        });
    let logo = div()
        .absolute()
        .top(px(68.))
        .when(!rtl, |d| d.left(px(14.)))
        .when(rtl, |d| d.right(px(14.)))
        .p(px(5.))
        .rounded(px(20.))
        .bg(bg)
        .child(crate::ui::frame::square_avatar(
            pr.icon.clone(),
            &pr.name,
            72.,
        ));

    let name = crate::ui::kit::hrow()
        .gap(px(6.))
        .min_w_0()
        .max_w_full()
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_size(px(18.))
                .line_height(px(24.))
                .font_weight(FontWeight::BOLD)
                .child(pr.name.clone()),
        )
        .when_some(pr.tag.clone(), |d, look| {
            d.child(crate::ui::settings::server::server_tag::pill(p, &look))
        });

    let dot = |online: bool| {
        div()
            .size(px(8.))
            .rounded_full()
            .bg(if online { p.success } else { p.fg_muted })
    };
    let fact = |online: bool, text: String| {
        crate::ui::kit::hrow()
            .gap(px(6.))
            .items_center()
            .child(dot(online))
            .child(text)
    };
    let meta = crate::ui::kit::hrow()
        .flex_wrap()
        .gap_x(px(14.))
        .gap_y(px(4.))
        .text_size(px(13.))
        .text_color(p.fg_secondary)
        .when_some(pr.online, |d, n| {
            d.child(fact(
                true,
                tf(
                    "{0, plural, one {# online} other {# online}}",
                    &[zrzur_i18n::Arg::Int(n)],
                ),
            ))
        })
        .when_some(pr.members, |d, n| {
            d.child(fact(
                false,
                tf(
                    "{0, plural, one {# member} other {# members}}",
                    &[zrzur_i18n::Arg::Int(n)],
                ),
            ))
        });

    let chip = |child: AnyElement| {
        crate::ui::kit::hrow()
            .gap(px(4.))
            .max_w_full()
            .px(px(10.))
            .py(px(3.))
            .rounded_full()
            .border_1()
            .border_color(crate::ui::settings::parts::card_border())
            .text_size(px(12.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(p.fg_secondary)
            .child(child)
    };
    let shut = !whole;
    // closed, a message's card keeps its keywords for "Show details"
    let has_chips = (pr.link.is_some() || !pr.tags.is_empty()) && !(shut && more.is_some());
    let chips = crate::ui::kit::hrow()
        .flex_wrap()
        .gap(px(6.))
        .mt(px(6.))
        .when_some(pr.link.clone(), |d, l| {
            d.child(chip(
                crate::ui::kit::hrow()
                    .gap(px(4.))
                    .child(icon("link", 12., p.fg_muted))
                    .child(div().truncate().child(format!("zrzur.cc/{l}")))
                    .into_any_element(),
            ))
        })
        .children(
            pr.tags
                .iter()
                .map(|tag| chip(div().truncate().child(tag.clone()).into_any_element())),
        );

    let body = v_flex()
        .gap(px(6.))
        .pt(px(44.))
        .px(px(16.))
        .pb(px(16.))
        .when(!rtl, |d| d.items_start())
        .when(rtl, |d| d.items_end())
        .child(name)
        .child(meta)
        .when_some(since(server), |d, when| {
            d.child(div().text_size(px(13.)).text_color(p.fg_muted).child(
                crate::ui::dir_text::says_line(tf("Since {0}", &[arg(when)])),
            ))
        })
        .when_some(pr.description.clone(), |d, text| {
            let long = shut && (text.chars().count() > 110 || text.lines().count() > 3);
            d.child(
                div()
                    .relative()
                    .w_full()
                    .mt(px(4.))
                    .text_size(px(13.))
                    .line_height(px(18.))
                    .when(shut, |d| d.max_h(px(54.)).overflow_hidden())
                    .text_color(p.fg_secondary)
                    .child(
                        crate::ui::bidi_text::BidiText::new(
                            SharedString::from(format!("server-card-about-{server}")),
                            text,
                        )
                        .align(crate::ui::side::of_text()),
                    )
                    .when(long, |d| {
                        d.child(
                            div()
                                .absolute()
                                .left_0()
                                .right_0()
                                .bottom_0()
                                .h(px(30.))
                                .bg(linear_gradient(
                                    180.,
                                    linear_color_stop(bg.opacity(0.), 0.),
                                    linear_color_stop(bg, 1.),
                                )),
                        )
                    }),
            )
        })
        .when(has_chips, |d| d.child(chips))
        .when_some(more, |d, m| d.child(m))
        .when_some(error, |d, e| {
            d.child(div().text_size(px(13.)).text_color(p.danger).child(e))
        })
        .child(div().w_full().mt(px(10.)).child(button));
    [
        top.into_any_element(),
        logo.into_any_element(),
        body.into_any_element(),
    ]
}

/// `month: "short", year: "numeric"` from the server id's time
fn since(server: &str) -> Option<String> {
    use chrono::{Local, TimeZone};
    let ms = crate::ui::time::ulid_ms(server);
    if ms <= 0 {
        return None;
    }
    let at = Local.timestamp_millis_opt(ms).single()?;
    let locale = match zrzur_i18n::locale().code() {
        "ar" => chrono::Locale::ar_SA,
        "de" => chrono::Locale::de_DE,
        "fr" => chrono::Locale::fr_FR,
        "es" => chrono::Locale::es_ES,
        "ru" => chrono::Locale::ru_RU,
        "zh-Hans" => chrono::Locale::zh_CN,
        _ => chrono::Locale::en_US,
    };
    Some(
        crate::ui::dir_text::line(
            at.format_localized(
                if locale == chrono::Locale::zh_CN {
                    "%Y年%-m月"
                } else {
                    "%b %Y"
                },
                locale,
            )
            .to_string(),
        )
        .to_string(),
    )
}

use crate::theme::tokens::mix_opaque as mix; // (lane infra) color-mix, opaque

impl Render for ServerCard {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let rtl = is_rtl();
        let card = v_flex()
            .relative()
            .w(px(320.))
            .overflow_hidden()
            .text_color(p.fg_primary)
            .bg(crate::ui::menus::look::popover_bg())
            .border_1()
            .border_color(crate::ui::menus::look::popover_border())
            .rounded(px(14.))
            .shadow(crate::ui::menus::look::shadow());
        let pr = match &self.load {
            Load::Ready(pr) => pr.clone(),
            other => {
                let text = if matches!(other, Load::Hidden) {
                    t("This server can't be seen.")
                } else {
                    t("Loading…")
                };
                return card
                    .child(
                        div()
                            .p(px(16.))
                            .text_size(px(14.))
                            .text_color(p.fg_secondary)
                            .when(rtl, |d| d.text_right())
                            .child(text.into_owned()),
                    )
                    .into_any_element();
            }
        };
        let action = card_action(pr.member, &pr.access, self.join);
        let busy = self.join == JoinState::Busy;
        let button = match action {
            Action::Open => parts::button(
                &p,
                "server-card-open",
                t_ctx("server-card-action", "Open").into_owned(),
                Variant::Tonal,
            )
            .on_click(cx.listener(|this, _, _, cx| this.open(cx))),
            Action::Closed => parts::button(
                &p,
                "server-card-closed",
                t_ctx("server-access", "Closed").into_owned(),
                Variant::Tonal,
            )
            .opacity(0.5)
            .cursor_default()
            .child(icon("lock-simple", 14., p.fg_primary)),
            Action::Requested => parts::button(
                &p,
                "server-card-requested",
                t("Request sent").into_owned(),
                Variant::Tonal,
            )
            .opacity(0.5)
            .cursor_default(),
            Action::Request | Action::Join => {
                let label = if action == Action::Request {
                    t("Request to join")
                } else {
                    t("Join")
                };
                parts::button(&p, "server-card-join", label.into_owned(), Variant::Filled)
                    .when(busy, |d| d.opacity(0.5).cursor_default())
                    .when(!busy, |d| {
                        d.on_click(cx.listener(|this, _, window, cx| this.join(window, cx)))
                    })
            }
        };

        let bg = crate::ui::menus::look::popover_bg();
        card.children(face(
            &p,
            &pr,
            &self.server,
            bg,
            13.,
            false,
            None,
            self.error.clone(),
            button.w_full().into_any_element(),
        ))
        .into_any_element()
    }
}

// --------------------------------------------------------------------- host

struct Host {
    open: Option<(Entity<ServerCard>, Point<Pixels>)>,
    focus: FocusHandle,
}

struct HostGlobal(Entity<Host>);
impl gpui::Global for HostGlobal {}

fn host(cx: &mut App) -> Entity<Host> {
    if let Some(h) = cx.try_global::<HostGlobal>() {
        return h.0.clone();
    }
    let h = cx.new(|cx| Host {
        open: None,
        focus: cx.focus_handle(),
    });
    cx.set_global(HostGlobal(h.clone()));
    h
}

/// Opens the card for `server` at `at` (the press)
pub fn open(
    state: &Entity<AppState>,
    server: &str,
    at: Point<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    let view = cx.new(|cx| ServerCard::new(state.clone(), server.to_owned(), cx));
    let h = host(cx);
    h.update(cx, |host, cx| {
        host.open = Some((view, at));
        cx.notify();
    });
    let focus = h.read(cx).focus.clone();
    window.focus(&focus, cx);
}

/// Closes the card
pub fn close(cx: &mut App) {
    if cx.try_global::<HostGlobal>().is_none() {
        return;
    }
    host(cx).update(cx, |host, cx| {
        if host.open.take().is_some() {
            cx.notify();
        }
    });
}

/// Whether the card is open
pub fn is_open(cx: &App) -> bool {
    cx.try_global::<HostGlobal>()
        .is_some_and(|h| h.0.read(cx).open.is_some())
}

/// The layer for the window root
pub fn overlay(cx: &mut App) -> AnyElement {
    host(cx).into_any_element()
}

impl Render for Host {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some((view, at)) = self.open.clone() else {
            return div().into_any_element();
        };
        let card = div()
            .id("server-tag-card")
            .occlude()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, ev: &gpui::KeyDownEvent, _, cx| {
                if ev.keystroke.key == "escape" {
                    this.open = None;
                    cx.notify();
                    cx.stop_propagation();
                }
            }))
            .on_mouse_down_out(cx.listener(|this, _: &gpui::MouseDownEvent, _, cx| {
                this.open = None;
                cx.notify();
            }))
            .child(view);
        // above dialogs (the full profile), under the context menus
        deferred(
            anchored()
                .position(at)
                .snap_to_window_with_margin(Edges::all(px(8.)))
                .child(card),
        )
        .with_priority(150)
        .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_way_in() {
        assert_eq!(card_action(true, "Locked", JoinState::Idle), Action::Open);
        assert_eq!(
            card_action(false, "Locked", JoinState::Idle),
            Action::Closed
        );
        assert_eq!(
            card_action(false, "Open", JoinState::Closed),
            Action::Closed
        );
        assert_eq!(
            card_action(false, "Approval", JoinState::Requested),
            Action::Requested
        );
        assert_eq!(
            card_action(false, "Approval", JoinState::Idle),
            Action::Request
        );
        assert_eq!(card_action(false, "Open", JoinState::Busy), Action::Join);
    }

    #[test]
    fn files_stay_on_the_media_host() {
        let base = Some("https://m.example");
        assert_eq!(
            file_url(base, Some(&Value::from("abc_1")), "icons").as_deref(),
            Some("https://m.example/icons/abc_1")
        );
        assert_eq!(file_url(base, Some(&Value::from("../x")), "icons"), None);
        let obj = serde_json::json!({ "_id": "z9", "tag": "banners" });
        assert_eq!(
            file_url(base, Some(&obj), "icons").as_deref(),
            Some("https://m.example/banners/z9")
        );
    }
}

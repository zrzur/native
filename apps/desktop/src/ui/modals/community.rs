//! Ticket, application and Steam dialogs (lane dlgmsg), ported one to one
//! from `components/modal/modals/`:
//!
//! | web                     | here                            |
//! |-------------------------|---------------------------------|
//! | `CloseTicket.tsx`       | [`open_close_ticket`]           |
//! | `OpenTicket.tsx`        | [`open_open_ticket`]            |
//! | `ApplyApplication.tsx`  | [`open_apply_application`]      |
//! | `SteamGames.tsx`        | [`open_steam_games`]            |

use crate::ui::kit::select::{SelectItem, SelectMenu}; // (lane controls) the app's one select
#[allow(unused_imports)]
use crate::ui::side::Side as _;
use std::rc::Rc;

use gpui::{
    App, AppContext, Context, Entity, FontWeight, InteractiveElement, IntoElement, ObjectFit,
    ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, StyledImage, Window,
    div, img, prelude::FluentBuilder, px, relative,
};
use gpui_component::{Icon, WindowExt as _, input::InputState, v_flex};
use gpui_kit_assets::IconName as L;
use serde_json::{Value, json};
use zrzur_core::models as v0;
use zrzur_i18n::{t, t_ctx};

use super::frame::{self, Action, Frame, Size};
use super::kit;
use crate::state::{AppState, Route};
use crate::ui::settings::parts::{self, hrow};
use crate::ui::{arg, colors, tf};

use crate::theme::tokens::hex; // (lane infra) one hex helper

/// A footer action that calls a method of the dialog view.
pub(super) fn act<V: 'static>(
    me: &Entity<V>,
    f: fn(&mut V, &mut Window, &mut Context<V>),
) -> impl Fn(&mut Window, &mut App) + 'static {
    let me = me.downgrade();
    move |window, cx| {
        let _ = me.update(cx, |v, cx| f(v, window, cx));
    }
}

/// A web link from a dialog. The web opens these through its link warning
/// (`link_warning`); until that dialog is native the address (already
/// checked to be one of Steam's own https pages) opens directly.
fn open_link(url: &str, _window: &mut Window, cx: &mut App) {
    cx.open_url(url);
}

// ---------------------------------------------------------- CloseTicket

/// "Close this ticket?" for a ticket channel.
pub fn open_close_ticket(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    channel: &str,
) -> Entity<CloseTicket> {
    let (server, opener) = match state.read(cx).store.channels.get(channel) {
        Some(v0::Channel::TextChannel { server, ticket, .. }) => (
            server.clone(),
            ticket
                .as_ref()
                .map(|t| t.opener.clone())
                .unwrap_or_default(),
        ),
        _ => (String::new(), String::new()),
    };
    let mine = state.read(cx).store.me.as_deref() == Some(opener.as_str());
    let view = cx.new(|_| CloseTicket {
        state: state.clone(),
        server,
        channel: channel.to_owned(),
        mine,
        busy: false,
        error: None,
    });
    frame::open(window, cx, Size::Sm, false, view.clone());
    super::dev_view(cx, &view, CloseTicket::dev);
    view
}

pub struct CloseTicket {
    state: Entity<AppState>,
    server: String,
    channel: String,
    mine: bool,
    busy: bool,
    error: Option<String>,
}

impl CloseTicket {
    /// `ok`
    pub fn dev(&mut self, cmd: &str, _: &str, window: &mut Window, cx: &mut Context<Self>) {
        if cmd == "ok" {
            self.close(window, cx);
        }
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.error = None;
        cx.notify();
        let (server, channel) = (self.server.clone(), self.channel.clone());
        super::call(
            &self.state,
            window,
            cx,
            move |api| async move { api.close_server_ticket(&server, &channel, None).await },
            |this: &mut Self, r, window, cx| {
                this.busy = false;
                match r {
                    Ok(()) => window.close_dialog(cx),
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }
}

impl Render for CloseTicket {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let me = cx.entity();
        let description = if self.mine {
            t(
                "You will no longer see this ticket. The staff keep it and can open it again for you.",
            )
        } else {
            t(
                "The member who opened it will no longer see it. You can reopen it or delete it later.",
            )
        };
        Frame::new("close-ticket")
            .title(t("Close this ticket?").into_owned())
            .description(description.into_owned())
            .error(self.error.clone())
            .disabled(self.busy)
            .action(Action::cancel())
            .action(
                Action::new(t("Close ticket").into_owned())
                    .loading(self.busy)
                    .on_click(act(&me, Self::close)),
            )
    }
}

// ----------------------------------------------------------- OpenTicket

/// One kind of ticket (`TicketType`) as the dialog lists it.
#[derive(Clone)]
struct TicketKind {
    id: String,
    name: String,
    emoji: Option<String>,
    description: Option<String>,
}

/// "Open a ticket" in a server. `kind`: a panel's button chose it already.
pub fn open_open_ticket(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    server: &str,
    kind: Option<String>,
) -> Entity<OpenTicket> {
    let tickets = state
        .read(cx)
        .store
        .servers
        .get(server)
        .and_then(|s| s.tickets.clone());
    let kinds: Vec<TicketKind> = tickets
        .as_ref()
        .map(|t| {
            t.types
                .iter()
                .map(|k| TicketKind {
                    id: k.id.clone(),
                    name: k.name.clone(),
                    emoji: k.emoji.clone().filter(|e| !e.is_empty()),
                    description: k.description.clone().filter(|d| !d.is_empty()),
                })
                .collect()
        })
        .unwrap_or_default();
    let max_open = tickets.as_ref().map(|t| t.max_open).unwrap_or(0);
    let fixed = kind.is_some();
    let chosen = kind.or_else(|| (kinds.len() == 1).then(|| kinds[0].id.clone()));
    let view = cx.new(|cx| OpenTicket {
        state: state.clone(),
        server: server.to_owned(),
        kinds,
        fixed,
        max_open,
        kind: chosen,
        subject: cx.new(|cx| InputState::new(window, cx)),
        busy: false,
        error: None,
    });
    frame::open(window, cx, frame::CARD, false, view.clone());
    super::dev_view(cx, &view, OpenTicket::dev);
    view
}

pub struct OpenTicket {
    state: Entity<AppState>,
    server: String,
    kinds: Vec<TicketKind>,
    fixed: bool,
    max_open: u8,
    kind: Option<String>,
    subject: Entity<InputState>,
    busy: bool,
    error: Option<String>,
}

impl OpenTicket {
    /// `kind <n>` (0-based), `type <subject>`, `ok`
    pub fn dev(&mut self, cmd: &str, arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            "kind" => {
                if let Some(k) = arg.parse::<usize>().ok().and_then(|i| self.kinds.get(i)) {
                    self.kind = Some(k.id.clone());
                }
            }
            "type" => self
                .subject
                .update(cx, |s, cx| s.set_value(arg.to_owned(), window, cx)),
            "ok" => self.open(window, cx),
            _ => {}
        }
        cx.notify();
    }

    /// The member's open ticket, when they may have only one (`toOpenTicket`).
    fn existing(&self, cx: &App) -> Option<String> {
        if self.max_open.max(1) > 1 {
            return None;
        }
        let s = self.state.read(cx);
        let me = s.store.me.clone()?;
        let server = s.store.servers.get(&self.server)?;
        server
            .channels
            .iter()
            .find_map(|id| match s.store.channels.get(id) {
                Some(v0::Channel::TextChannel {
                    ticket: Some(t), ..
                }) if !t.closed && t.opener == me => Some(id.clone()),
                _ => None,
            })
    }

    fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy || (self.kind.is_none() && !self.kinds.is_empty()) {
            return;
        }
        let already = t("You already have an open ticket: here it is. Close it to open a new one.")
            .into_owned();
        if let Some(channel) = self.existing(cx) {
            let server = self.server.clone();
            self.state.update(cx, |s, cx| {
                s.navigate(Route::Channel { server, channel }, cx)
            });
            window.close_dialog(cx);
            crate::ui::kit::snackbar::notify(already.clone(), cx);
            return;
        }
        let subject = self.subject.read(cx).value().trim().to_owned();
        let mut body = serde_json::Map::new();
        if let Some(k) = &self.kind {
            body.insert("kind".into(), json!(k));
        }
        if !subject.is_empty() {
            body.insert("subject".into(), json!(subject));
        }
        let body = Value::Object(body);
        self.busy = true;
        self.error = None;
        cx.notify();
        let server = self.server.clone();
        let asked = chrono::Utc::now().timestamp_millis();
        super::call(
            &self.state,
            window,
            cx,
            move |api| async move { api.open_server_ticket(&server, &body).await },
            move |this: &mut Self, r, window, cx| {
                this.busy = false;
                match r {
                    Ok(channel) => {
                        let id = channel
                            .get("_id")
                            .and_then(|v| v.as_str())
                            .unwrap_or_default()
                            .to_owned();
                        // the server answers with the member's open ticket
                        // when they have one, made well before this request
                        let old = crate::ui::time::ulid_ms(&id) < asked - 60_000;
                        if let Ok(ch) = serde_json::from_value::<v0::Channel>(channel) {
                            this.state.update(cx, |s, cx| s.upsert_channel(ch, cx));
                        }
                        let server = this.server.clone();
                        this.state.update(cx, |s, cx| {
                            s.navigate(
                                Route::Channel {
                                    server,
                                    channel: id,
                                },
                                cx,
                            )
                        });
                        window.close_dialog(cx);
                        if old {
                            crate::ui::kit::snackbar::notify(already.clone(), cx);
                        }
                    }
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }
}

impl Render for OpenTicket {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let me = cx.entity();
        let (hover, selected) = (p.hover, p.selected);
        let mut list = v_flex()
            .w_full()
            .overflow_hidden()
            .rounded(px(frame::BOX_RADIUS))
            .border_1()
            .border_color(frame::box_border())
            .bg(frame::box_bg());
        for (i, kind) in self.kinds.iter().enumerate() {
            let checked = self.kind.as_deref() == Some(kind.id.as_str());
            let id = kind.id.clone();
            let me2 = me.downgrade();
            list = list.child(
                hrow()
                    .id(("ticket-kind", i))
                    .relative()
                    .w_full()
                    .min_h(px(48.))
                    .py(px(12.))
                    .px(px(16.))
                    .gap(px(12.))
                    .items_center()
                    .cursor_pointer()
                    .text_size(px(14.))
                    .line_height(px(20.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(p.fg_primary)
                    .when(checked, |d| d.bg(selected))
                    .hover(move |d| d.bg(hover))
                    .on_click(move |_, _, cx| {
                        let id = id.clone();
                        let _ = me2.update(cx, |this, cx| {
                            this.kind = Some(id);
                            cx.notify();
                        });
                    })
                    .when(i > 0, |d| d.child(parts::hairline()))
                    // the radio mark: a ring, the accent ring when chosen
                    .child(
                        div()
                            .flex_none()
                            .size(px(18.))
                            .rounded_full()
                            .border(px(if checked { 5. } else { 2. }))
                            .border_color(if checked { p.accent } else { p.fg_muted }),
                    )
                    .when_some(kind.emoji.clone(), |d, e| {
                        d.child(
                            div()
                                .flex_none()
                                .text_size(px(18.))
                                .line_height(px(20.))
                                .child(e),
                        )
                    })
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(div().child(kind.name.clone()))
                            .when_some(kind.description.clone(), |d, line| {
                                d.child(
                                    div()
                                        .text_size(px(12.))
                                        .font_weight(FontWeight::NORMAL)
                                        .text_color(p.fg_secondary)
                                        .child(line),
                                )
                            }),
                    ),
            );
        }
        let can_open = self.kind.is_some() || self.kinds.is_empty();
        // over the few words, under their own name
        let kinds =
            frame::creation_room(f32::from(window.viewport_size().height)) - 28. - 16. - 72.;
        Frame::new("open-ticket")
            .title(t("Open a ticket").into_owned())
            .description(
                t("A private channel between you and the staff of this server.").into_owned(),
            )
            .creation()
            .error(self.error.clone())
            .disabled(self.busy)
            .child(
                v_flex()
                    .w_full()
                    .gap(px(16.))
                    .when(!self.fixed && !self.kinds.is_empty(), |d| {
                        d.child(
                            v_flex()
                                .w_full()
                                .gap(px(8.))
                                .child(super::event_parts::label(
                                    &p,
                                    t("What is it about?").into_owned(),
                                    true,
                                ))
                                // as many kinds as the server has: they scroll by themselves
                                .child(super::event_parts::own_list("ticket-kinds", kinds, list)),
                        )
                    })
                    .child(
                        kit::field("ticket-subject", &self.subject)
                            .label(t("In a few words (optional)").into_owned())
                            .card()
                            .counter(100)
                            .render(window, cx),
                    ),
            )
            .action(Action::cancel())
            .action(
                Action::new(t("Open ticket").into_owned())
                    .loading(self.busy)
                    .disabled(!can_open)
                    .on_click(act(&me, Self::open)),
            )
    }
}

// ----------------------------------------------------- ApplyApplication

/// What happens with the chosen form: the web opens its questions in the
/// form window (`useApply`); a caller that has that window passes it here.
pub type OnApply = Rc<dyn Fn(String, &mut Window, &mut App)>;

#[derive(Clone)]
struct Form {
    id: String,
    title: String,
    description: Option<String>,
}

/// "Apply": choose one of a server's open forms.
pub fn open_apply_application(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    server: &str,
    on_apply: Option<OnApply>,
) -> Entity<ApplyApplication> {
    let view = cx.new(|_| ApplyApplication {
        state: state.clone(),
        on_apply,
        forms: None,
        chosen: None,
        error: None,
    });
    frame::open(window, cx, Size::Sm, false, view.clone());
    let server = server.to_owned();
    let st = state.clone();
    view.update(cx, |_, cx| {
        super::call(
            &st,
            window,
            cx,
            move |api| async move { api.member_application_forms(&server).await },
            |this: &mut ApplyApplication, r, _, cx| {
                match r {
                    Ok(v) => {
                        let forms = v
                            .get("forms")
                            .and_then(|f| f.as_array())
                            .cloned()
                            .unwrap_or_default();
                        this.forms = Some(
                            forms
                                .iter()
                                .filter(|f| {
                                    f.get("open").and_then(|o| o.as_bool()).unwrap_or(false)
                                })
                                .map(|f| Form {
                                    id: s(f, "_id").to_owned(),
                                    title: s(f, "title").to_owned(),
                                    description: Some(s(f, "description").to_owned())
                                        .filter(|d| !d.is_empty()),
                                })
                                .collect(),
                        );
                    }
                    Err(e) => {
                        this.forms = Some(vec![]);
                        this.error = Some(e);
                    }
                }
                cx.notify();
            },
        );
    });
    super::dev_view(cx, &view, ApplyApplication::dev);
    view
}

pub struct ApplyApplication {
    #[allow(dead_code)]
    state: Entity<AppState>,
    on_apply: Option<OnApply>,
    forms: Option<Vec<Form>>,
    chosen: Option<String>,
    error: Option<String>,
}

impl ApplyApplication {
    /// `choose <n>`, `ok`
    pub fn dev(&mut self, cmd: &str, arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            "choose" => {
                if let Some(f) = arg
                    .parse::<usize>()
                    .ok()
                    .and_then(|i| self.forms.as_ref()?.get(i))
                {
                    self.chosen = Some(f.id.clone());
                }
            }
            "ok" => self.apply(window, cx),
            _ => {}
        }
        cx.notify();
    }

    fn apply(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(form) = self.chosen.clone() else {
            return;
        };
        window.close_dialog(cx);
        if let Some(f) = self.on_apply.clone() {
            f(form, window, cx);
        }
    }
}

impl Render for ApplyApplication {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let me = cx.entity();
        let body = match &self.forms {
            None => div().into_any_element(),
            Some(forms) if forms.is_empty() => div()
                .text_size(px(14.))
                .line_height(px(20.))
                .text_color(p.fg_secondary)
                .child(crate::ui::dir_text::says(t(
                    "This server has no open forms right now.",
                )))
                .into_any_element(),
            Some(forms) => {
                let card_hover = p.card_hover;
                v_flex()
                    .w_full()
                    .gap(px(8.))
                    .children(forms.iter().enumerate().map(|(i, form)| {
                        let checked = self.chosen.as_deref() == Some(form.id.as_str());
                        let id = form.id.clone();
                        let me2 = me.downgrade();
                        hrow()
                            .id(("apply-form", i))
                            .w_full()
                            .min_h(px(68.))
                            .p(px(14.))
                            .gap(px(14.))
                            .items_center()
                            .rounded(px(12.))
                            .border_1()
                            .border_color(if checked {
                                p.accent
                            } else {
                                parts::card_border()
                            })
                            .bg(if checked { p.field } else { p.card })
                            .when(!checked, |d| d.hover(move |d| d.bg(card_hover)))
                            .cursor_pointer()
                            .text_size(px(14.))
                            .line_height(px(20.))
                            .text_color(p.fg_primary)
                            .on_click(move |_, _, cx| {
                                let id = id.clone();
                                let _ = me2.update(cx, |this, cx| {
                                    this.chosen = Some(id);
                                    cx.notify();
                                });
                            })
                            .child(
                                div()
                                    .flex_none()
                                    .size(px(40.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    // bare icon, no tile (Maher 2026-12-15)
                                    .text_color(if checked {
                                        p.accent_text
                                    } else {
                                        p.fg_secondary
                                    })
                                    .child(Icon::new(L::FileText).size(px(20.))),
                            )
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .gap(px(2.))
                                    .font_weight(FontWeight(650.))
                                    .child(div().child(form.title.clone()))
                                    .when_some(form.description.clone(), |d, line| {
                                        d.child(
                                            div()
                                                .text_size(px(13.))
                                                .line_height(px(18.))
                                                .font_weight(FontWeight::NORMAL)
                                                .text_color(p.fg_secondary)
                                                .child(line),
                                        )
                                    }),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .size(px(20.))
                                    .rounded_full()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .border(px(1.5))
                                    .border_color(if checked {
                                        p.accent
                                    } else {
                                        parts::field_border_hover()
                                    })
                                    .when(checked, |d| d.bg(p.accent))
                                    .text_color(if checked {
                                        gpui::white()
                                    } else {
                                        gpui::transparent_black()
                                    })
                                    .child(Icon::new(L::Check).size(px(12.))),
                            )
                    }))
                    .into_any_element()
            }
        };
        Frame::new("apply-application")
            .title(t_ctx("server applications", "Apply").into_owned())
            .description(t("What do you want to apply for?").into_owned())
            .error(self.error.clone())
            .child(body)
            .action(Action::cancel())
            .action(
                Action::new(t("Continue").into_owned())
                    .disabled(self.chosen.is_none())
                    .on_click(act(&me, Self::apply)),
            )
    }
}

// ------------------------------------------------------------ SteamGames

/// Hosts of Steam's pictures the server hands out; anything else is ignored.
const STEAM_IMAGE_HOSTS: [&str; 2] = ["media.steampowered.com", "cdn.cloudflare.steamstatic.com"];

/// `encodeURIComponent`
pub(super) fn encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z'
            | b'a'..=b'z'
            | b'0'..=b'9'
            | b'-'
            | b'_'
            | b'.'
            | b'!'
            | b'~'
            | b'*'
            | b'\''
            | b'('
            | b')' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// The host of an https address without user info, or nothing.
fn https_host(url: &str) -> Option<&str> {
    if url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return None;
    }
    let rest = url.strip_prefix("https://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    if authority.contains('@') || authority.is_empty() {
        return None;
    }
    Some(authority.split(':').next().unwrap_or(authority))
}

/// A Steam picture through the instance's media proxy (`steamImage`), so
/// the viewer never contacts Steam.
fn steam_image(state: &AppState, url: Option<&str>) -> Option<String> {
    let url = url?;
    let host = https_host(url)?;
    if !STEAM_IMAGE_HOSTS.contains(&host) {
        return None;
    }
    // (privacy lane) `proxyFile`, with the proxy ticket
    crate::ui::avatar::proxy_file(state, url)
}

/// Only the Steam store's own pages open from a game (`steamStoreUrl`).
fn steam_store_url(url: &str) -> Option<String> {
    (https_host(url)? == "store.steampowered.com").then(|| url.to_owned())
}

/// Only Steam's own profile pages open from a profile (`steamProfileUrl`).
fn steam_profile_url(url: &str) -> Option<String> {
    (https_host(url)? == "steamcommunity.com").then(|| url.to_owned())
}

/// A `YYYY-MM-DD` day in the reader's language (`formatDay`, dateStyle medium).
fn format_day(day: &str) -> String {
    match chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d") {
        Ok(d) => crate::ui::dir_text::line(
            d.format_localized(
                &crate::ui::time::intl_pattern("%e %b %Y"),
                super::events::chrono_locale(),
            )
            .to_string()
            .trim(),
        )
        .to_string(),
        Err(_) => day.to_owned(),
    }
}

fn number(n: f64) -> String {
    if n.fract() == 0. {
        zrzur_i18n::current().format_number(zrzur_i18n::Arg::Int(n as i64))
    } else {
        zrzur_i18n::current().format_number(zrzur_i18n::Arg::Float(n))
    }
}

/// `SteamTile`: a Steam picture through the proxy, or the name's first
/// letter on the tile colour.
fn steam_tile(url: Option<String>, name: &str, size: Option<f32>, cx: &App) -> gpui::Div {
    let p = colors(cx);
    let letter = name
        .trim()
        .chars()
        .next()
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_else(|| "?".into());
    let font = size.map(|s| (s * 0.45).round()).unwrap_or(28.);
    let base = div()
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .overflow_hidden()
        .rounded(px(8.))
        .bg(crate::ui::frame::tok::current().bg_raised)
        .text_color(p.fg_primary)
        .map(|d| match size {
            Some(s) => d.size(px(s)),
            None => d.w_full().h_full(),
        });
    match url {
        Some(u) => base.child(
            img(SharedString::from(u))
                .size_full()
                .rounded(px(8.))
                .object_fit(ObjectFit::Cover),
        ),
        None => base.child(
            div()
                .text_size(px(font))
                .font_weight(FontWeight::SEMIBOLD)
                .child(letter),
        ),
    }
}

/// "Games from Steam": the linked account, its most played games and the
/// latest achievements. `games` is the profile's `games` (`ProfileGames`).
pub fn open_steam_games(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    games: Value,
) -> Entity<SteamGames> {
    let view = cx.new(|_| SteamGames {
        state: state.clone(),
        games,
        game: None,
    });
    frame::open(window, cx, Size::Xl, false, view.clone());
    super::dev_view(cx, &view, SteamGames::dev);
    view
}

pub struct SteamGames {
    state: Entity<AppState>,
    games: Value,
    /// the game filter (`appid`); none: every game
    game: Option<i64>,
}

impl SteamGames {
    /// `game <appid|all>`
    pub fn dev(&mut self, cmd: &str, arg: &str, _: &mut Window, cx: &mut Context<Self>) {
        if cmd == "game" {
            self.game = arg.parse().ok();
        }
        cx.notify();
    }
}

fn s<'a>(v: &'a Value, k: &str) -> &'a str {
    v.get(k).and_then(|x| x.as_str()).unwrap_or_default()
}
fn n(v: &Value, k: &str) -> Option<f64> {
    v.get(k).and_then(|x| x.as_f64())
}

impl Render for SteamGames {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let st = self.state.read(cx);
        let g = &self.games;
        let empty = vec![];
        let games = g.get("games").and_then(|x| x.as_array()).unwrap_or(&empty);
        let achievements = g
            .get("achievements")
            .and_then(|x| x.as_array())
            .unwrap_or(&empty);
        let divider = crate::ui::frame::tok::current().float_divider;
        let name = s(g, "display_name").to_owned();

        // head: the account's letter, its name and facts, View on Steam
        let mut facts = format!(
            "{} · {}",
            tf(
                "{0} games",
                &[arg(number(n(g, "game_count").unwrap_or(0.)))]
            ),
            tf(
                "{0} hours played",
                &[arg(number(n(g, "total_hours").unwrap_or(0.)))]
            ),
        );
        if !achievements.is_empty() {
            facts.push_str(" · ");
            facts.push_str(&tf(
                "{0} recent achievements",
                &[arg(number(achievements.len() as f64))],
            ));
        }
        let profile = steam_profile_url(s(g, "profile_url"));
        let letter = name
            .trim()
            .chars()
            .next()
            .map(|c| c.to_uppercase().to_string())
            .unwrap_or_else(|| "?".into());
        let head = hrow()
            .w_full()
            .items_center()
            .flex_wrap()
            .gap(px(12.))
            .child(
                div()
                    .rounded_full()
                    .border_2()
                    .border_color(hex(0x66C0F4).opacity(0.45))
                    .child(
                        div()
                            .size(px(48.))
                            .rounded_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .bg(hex(0x2A475E))
                            .text_color(hex(0xC7D5E0))
                            .text_size(px(22.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(letter),
                    ),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w(px(160.))
                    .child(
                        div()
                            .truncate()
                            .text_size(px(18.))
                            .line_height(px(26.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.fg_primary)
                            .child(name),
                    )
                    .child(
                        div()
                            .text_size(px(13.))
                            .line_height(px(20.))
                            .text_color(p.fg_secondary)
                            .child(facts),
                    ),
            )
            .when_some(profile, |d, url| {
                d.child(
                    parts::button(
                        &p,
                        "steam-profile",
                        t("View on Steam").into_owned(),
                        parts::Variant::Outlined,
                    )
                    .on_click(move |_, window, cx| open_link(&url, window, cx)),
                )
            });

        let heading = |s: String| {
            div()
                .text_size(px(15.))
                .line_height(px(22.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(p.fg_primary)
                .child(s)
        };

        // most played: cards, three to a row (auto-fill of 192px in 640)
        let float_hover = frame::float_hover();
        let mut grid = v_flex().w_full().gap(px(12.));
        for (row, chunk) in games.chunks(3).enumerate() {
            let mut line = hrow().w_full().gap(px(12.)).items_stretch();
            for (col, item) in chunk.iter().enumerate() {
                let index = row * 3 + col;
                let store = steam_store_url(s(item, "store_url"));
                let picture = steam_image(st, item.get("header_url").and_then(|x| x.as_str()))
                    .or_else(|| steam_image(st, item.get("icon_url").and_then(|x| x.as_str())));
                let total = n(item, "achievements_total").unwrap_or(0.);
                let unlocked = n(item, "achievements_unlocked").unwrap_or(0.);
                let rank_bg = match index {
                    0 => Some(hex(0xE9C46A)),
                    1 => Some(hex(0xD6DBE4)),
                    2 => Some(hex(0xD99A6C)),
                    _ => None,
                };
                let card = v_flex()
                    .id(("steam-game", index))
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .rounded(px(14.))
                    .border_1()
                    .border_color(divider)
                    .bg(frame::box_bg())
                    .cursor_pointer()
                    .hover(move |d| d.bg(float_hover))
                    .when_some(store, |d, url| {
                        d.on_click(move |_, window, cx| open_link(&url, window, cx))
                    })
                    .child(
                        div()
                            .relative()
                            .w_full()
                            .h(px(96.))
                            .overflow_hidden()
                            .child(steam_tile(picture, s(item, "name"), None, cx))
                            .when_some(rank_bg, |d, bg| {
                                d.child(
                                    div()
                                        .absolute()
                                        .top(px(8.))
                                        .left(px(8.))
                                        .min_w(px(24.))
                                        .h(px(24.))
                                        .px(px(6.))
                                        .rounded_full()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .bg(bg)
                                        .text_size(px(12.))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(hex(0x1A1206))
                                        .child((index + 1).to_string()),
                                )
                            }),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .p(px(12.))
                            .gap(px(4.))
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(15.))
                                    .line_height(px(20.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.fg_primary)
                                    .child(s(item, "name").to_owned()),
                            )
                            .when(total > 0., |d| {
                                d.child(
                                    div()
                                        .from_start()
                                        .w_full()
                                        .h(px(4.))
                                        .my(px(4.))
                                        .rounded_full()
                                        .bg(divider)
                                        .overflow_hidden()
                                        .child(
                                            div()
                                                .h_full()
                                                .rounded_full()
                                                .bg(p.live)
                                                .w(relative((unlocked / total).min(1.) as f32)),
                                        ),
                                )
                            })
                            .child(div().flex_1())
                            .child(
                                hrow()
                                    .w_full()
                                    .justify_between()
                                    .gap(px(8.))
                                    .text_size(px(12.))
                                    .line_height(px(16.))
                                    .text_color(p.fg_secondary)
                                    .child(div().min_w_0().when(total > 0., |d| {
                                        d.child(crate::ui::dir_text::says_line(tf(
                                            "{0} of {1} achievements",
                                            &[arg(number(unlocked)), arg(number(total))],
                                        )))
                                    }))
                                    .child(
                                        hrow()
                                            .flex_none()
                                            .items_center()
                                            .gap(px(4.))
                                            .child(Icon::new(L::Clock).size(px(13.)))
                                            .child(crate::ui::dir_text::says_line(tf(
                                                "{0} h",
                                                &[arg(number(n(item, "hours").unwrap_or(0.)))],
                                            ))),
                                    ),
                            ),
                    );
                line = line.child(card);
            }
            for _ in chunk.len()..3 {
                line = line.child(div().flex_1());
            }
            grid = grid.child(line);
        }

        // achievements of the chosen game, two to a row (280px cells)
        let with_achievements: Vec<(i64, String)> = games
            .iter()
            .filter_map(|g| {
                let id = g.get("appid")?.as_i64()?;
                achievements
                    .iter()
                    .any(|a| a.get("appid").and_then(|x| x.as_i64()) == Some(id))
                    .then(|| (id, s(g, "name").to_owned()))
            })
            .collect();
        let shown: Vec<&Value> = achievements
            .iter()
            .filter(|a| self.game.is_none() || a.get("appid").and_then(|x| x.as_i64()) == self.game)
            .collect();
        let mut ach = v_flex().w_full().gap(px(8.));
        for chunk in shown.chunks(2) {
            let mut line = hrow().w_full().gap(px(8.));
            for a in chunk {
                let pic = steam_image(st, a.get("icon_url").and_then(|x| x.as_str()));
                line = line.child(
                    hrow()
                        .flex_1()
                        .min_w_0()
                        .items_center()
                        .gap(px(12.))
                        .p(px(12.))
                        .rounded(px(14.))
                        .border_1()
                        .border_color(divider)
                        .bg(frame::box_bg())
                        .child(steam_tile(pic, s(a, "name"), Some(40.), cx))
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .child(
                                    div()
                                        .truncate()
                                        .text_size(px(15.))
                                        .line_height(px(20.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(p.fg_primary)
                                        .child(s(a, "name").to_owned()),
                                )
                                .when(!s(a, "description").is_empty(), |d| {
                                    d.child(
                                        div()
                                            .truncate()
                                            .text_size(px(13.))
                                            .line_height(px(20.))
                                            .text_color(p.fg_secondary)
                                            .child(s(a, "description").to_owned()),
                                    )
                                })
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .line_height(px(16.))
                                        .text_color(p.fg_secondary)
                                        .child(format!(
                                            "{} · {}",
                                            s(a, "game"),
                                            format_day(s(a, "unlocked_on"))
                                        )),
                                ),
                        ),
                );
            }
            if chunk.len() < 2 {
                line = line.child(div().flex_1());
            }
            ach = ach.child(line);
        }
        let filter_label = match self.game {
            None => t("All games").into_owned(),
            Some(id) => with_achievements
                .iter()
                .find(|(g, _)| *g == id)
                .map(|(_, n)| n.clone())
                .unwrap_or_default(),
        };
        let me = cx.entity().downgrade();
        let options = with_achievements.clone();
        let filter = v_flex()
            .w(px(240.))
            .gap(px(8.))
            .child(frame::field_label(&p, t("Game").into_owned()))
            .child(parts::select(
                &p,
                "steam-game-filter",
                filter_label,
                240.,
                move |menu, _, _| {
                    let all = {
                        let me = me.clone();
                        SelectItem::new(t("All games").into_owned()).on_click(move |_, _, cx| {
                            let _ = me.update(cx, |this, cx| {
                                this.game = None;
                                cx.notify();
                            });
                        })
                    };
                    let mut menu = menu.item(all);
                    for (id, name) in options.iter().cloned() {
                        let me = me.clone();
                        menu = menu.item(
                            SelectItem::new(crate::ui::dir_text::auto_line(&name)).on_click(
                                move |_, _, cx| {
                                    let _ = me.update(cx, |this, cx| {
                                        this.game = Some(id);
                                        cx.notify();
                                    });
                                },
                            ),
                        );
                    }
                    menu
                },
            ));

        let body = v_flex()
            .w_full()
            .min_w_0()
            .gap(px(24.))
            .child(head)
            .when(!games.is_empty(), |d| {
                d.child(v_flex().w_full().gap(px(12.)).child(heading(t("Most played").into_owned())).child(grid))
            })
            .when(!achievements.is_empty(), |d| {
                d.child(
                    v_flex()
                        .w_full()
                        .gap(px(12.))
                        .child(
                            hrow()
                                .w_full()
                                .items_end()
                                .justify_between()
                                .flex_wrap()
                                .gap(px(12.))
                                .child(heading(t("Latest achievements").into_owned()))
                                .when(with_achievements.len() > 1, |d| d.child(filter)),
                        )
                        .child(ach),
                )
            })
            .child(
                div()
                    .pt(px(16.))
                    .border_t_1()
                    .border_color(divider)
                    .text_size(px(12.))
                    .line_height(px(16.))
                    .text_color(p.fg_secondary)
                    .child(crate::ui::dir_text::says(t("From Steam. Steam is a trademark of Valve Corporation; Zrzur is not affiliated with Valve. Game pictures, achievement names and icons belong to their owners."))),
            );
        Frame::new("steam-games")
            .title(t("Games from Steam").into_owned())
            .child(body)
    }
}

// ------------------------------------------------------------ dev

/// `modal close-ticket <channel>`, `modal open-ticket <server> [kind]`,
/// `modal apply <server>`, `modal steam-games <user>` (that user's
/// profile games).
pub fn dev_modal(
    name: &str,
    args: &[String],
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
) -> bool {
    let a = args.first().cloned().unwrap_or_default();
    match name {
        "close-ticket" => {
            open_close_ticket(window, cx, state, &a);
        }
        "open-ticket" => {
            open_open_ticket(window, cx, state, &a, args.get(1).cloned());
        }
        "apply" => {
            open_apply_application(window, cx, state, &a, None);
        }
        "steam-games" => {
            let Some(api) = state.read(cx).api.clone() else {
                return true;
            };
            let user = if a.is_empty() {
                state.read(cx).store.me.clone().unwrap_or_default()
            } else {
                a
            };
            let state = state.clone();
            let handle = window.window_handle();
            cx.spawn(async move |cx| {
                let r = crate::runtime::run(async move { api.profile_json(&user).await }).await;
                let games = match r {
                    Ok(Ok(v)) => v.get("games").cloned(),
                    _ => None,
                };
                let games = games.unwrap_or_else(
                    || json!({ "display_name": "Steam", "profile_url": "", "games": [], "achievements": [] }),
                );
                let _ = handle.update(cx, |_, window, cx| {
                    open_steam_games(window, cx, &state, games);
                });
            })
            .detach();
        }
        _ => return false,
    }
    true
}

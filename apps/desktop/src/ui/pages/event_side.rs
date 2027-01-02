//! (lane pages) The panels beside and under an event's page, ported from
//! `src/interface/events`:
//!
//! | web                                      | here                         |
//! |------------------------------------------|------------------------------|
//! | `EventDetail.tsx` `People` ("Who is coming") | [`EventPeople`]          |
//! | `EventStats.tsx` `EventStats` ("Numbers") | [`EventPeople::render_stats`] |
//! | `EventShare.tsx` `EventShare` (share link, invitation links) | [`EventShare`] |
//! | `eventLinks.ts` `eventIcs`, `icsFileName`, `shareLink`, `invitationLink` | [`event_ics`], [`ics_file_name`], [`share_link`], [`invitation_link`] |
//! | `eventCovers.tsx` `EventCover`           | [`event_cover`]              |
//!
//! Routes: `GET …/attendees?answer&after&limit` (with `X-Audit-Log-Reason`),
//! `DELETE …/attendees/:user`, `POST …/attendees/:user/seat`, `GET …/stats`,
//! `PUT|DELETE …/link`, `GET|POST …/invitations`, `DELETE …/invitations/:code`.

use crate::ui::side::Side as _;
use chrono::{DateTime, Utc};
use gpui::{
    AnyElement, App, AppContext, ClipboardItem, Context, Entity, FontWeight, InteractiveElement,
    IntoElement, ObjectFit, ParentElement, Render, SharedString, StatefulInteractiveElement,
    Styled, StyledImage, WeakEntity, Window, div, img, prelude::FluentBuilder, px,
};
use gpui_component::input::{InputEvent, InputState};
use gpui_component::v_flex;
use gpui_kit_assets::IconName as L;
use serde_json::{Value, json};
use zrzur_core::routes_core::EventAction;
use zrzur_i18n::{t, t_ctx};

use super::super::home_kit::{self as kit, hrow, tok};
use super::super::settings::parts::{self, Row, Variant, row, section};
use super::events::{self, EventStore, js};
use crate::state::AppState;

// ------------------------------------------------------------- links

/// The app's own address (`eventAppOrigin`): the configured app, never an
/// upstream site.
pub fn app_origin(s: &AppState) -> String {
    let configured = s
        .config
        .as_ref()
        .map(|c| c.app.trim_end_matches('/').to_owned())
        .filter(|a| {
            let lower = a.to_ascii_lowercase();
            (lower.starts_with("https://") || lower.starts_with("http://"))
                && !["stoat.chat", "revolt.chat"]
                    .iter()
                    .any(|d| lower.contains(d))
        });
    // (fixP) Zrzur's own links go out as own_links.rs builds them (zrzur.cc
    // first); only another instance's app keeps its own address
    match configured {
        Some(a) if !crate::ui::own_links::is_zrzur_app(&a) => a,
        _ => crate::ui::own_links::place_origin(),
    }
}

/// `sharePath` + `shareLink`
pub fn share_link(base: &str, link: &Value) -> Option<String> {
    let code = js(link, "code")?;
    Some(match js(link, "name").filter(|n| !n.is_empty()) {
        Some(name) => format!("{base}/e/{name}-{code}"),
        None => format!("{base}/e/{code}"),
    })
}

/// `invitationLink`
pub fn invitation_link(base: &str, code: &str) -> String {
    format!("{base}/e/join/{code}")
}

/// The link that opens an event: its share link, or its address in the app.
pub fn link_of_event(s: &AppState, v: &Value) -> String {
    let origin = app_origin(s);
    if let Some(l) = v.get("link").and_then(|l| share_link(&origin, l)) {
        return l;
    }
    format!(
        "{origin}/server/{}/events/{}",
        js(v, "server").unwrap_or_default(),
        js(v, "_id").unwrap_or_default()
    )
}

// ------------------------------------------------------------ calendar file

/// `icsText`: escapes a text value (RFC 5545, 3.3.11); every line break
/// becomes `\n` so a text cannot add lines of its own.
fn ics_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' => out.push_str("\\\\"),
            ';' => out.push_str("\\;"),
            ',' => out.push_str("\\,"),
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                out.push_str("\\n")
            }
            '\n' | '\u{2028}' | '\u{2029}' => out.push_str("\\n"),
            c => out.push(c),
        }
    }
    out
}

/// `fold`: lines of at most 75 bytes; a continued line starts with a space.
fn fold(line: &str) -> String {
    let mut out: Vec<String> = vec![];
    let mut current = String::new();
    let mut size = 0;
    for c in line.chars() {
        let bytes = c.len_utf8();
        if size + bytes > 75 {
            out.push(std::mem::take(&mut current));
            current.push(' ');
            size = 1;
        }
        current.push(c);
        size += bytes;
    }
    out.push(current);
    out.join("\r\n")
}

fn utc_stamp(t: DateTime<Utc>) -> String {
    t.format("%Y%m%dT%H%M%SZ").to_string()
}

/// `eventIcs`: the event as a calendar file. A repeating event keeps its
/// local time in the organiser's time zone; nothing about who comes is in it.
pub fn event_ics(v: &Value, place: Option<&str>, url: &str) -> String {
    let start_ms = events::starts_ms(v);
    let end_ms = events::parse_ms(js(v, "ends_at")).unwrap_or(start_ms + 3_600_000);
    let start = DateTime::<Utc>::from_timestamp_millis(start_ms).unwrap_or_default();
    let end = DateTime::<Utc>::from_timestamp_millis(end_ms).unwrap_or_default();
    let rule = match js(v, "repeat") {
        Some("Daily") => Some("FREQ=DAILY"),
        Some("Weekly") => Some("FREQ=WEEKLY"),
        Some("EveryTwoWeeks") => Some("FREQ=WEEKLY;INTERVAL=2"),
        Some("Monthly") => Some("FREQ=MONTHLY"),
        _ => None,
    };
    let mut lines = vec![
        "BEGIN:VCALENDAR".to_owned(),
        "VERSION:2.0".to_owned(),
        "PRODID:-//Zrzur//Events//EN".to_owned(),
        "CALSCALE:GREGORIAN".to_owned(),
        "METHOD:PUBLISH".to_owned(),
        "BEGIN:VEVENT".to_owned(),
        format!("UID:{}@zrzur", js(v, "_id").unwrap_or_default()),
        format!("DTSTAMP:{}", utc_stamp(Utc::now())),
        // the app has no time zone database: the times go in UTC (the web
        // writes a repeating event in its organiser's zone)
        format!("DTSTART:{}", utc_stamp(start)),
        format!("DTEND:{}", utc_stamp(end)),
    ];
    lines.push(format!(
        "SUMMARY:{}",
        ics_text(js(v, "title").unwrap_or_default())
    ));
    let description: Vec<&str> = [
        js(v, "description")
            .map(str::trim)
            .filter(|d| !d.is_empty()),
        Some(url),
    ]
    .into_iter()
    .flatten()
    .collect();
    lines.push(format!(
        "DESCRIPTION:{}",
        ics_text(&description.join("\n\n"))
    ));
    if let Some(p) = place.filter(|p| !p.is_empty()) {
        lines.push(format!("LOCATION:{}", ics_text(p)));
    }
    lines.push(format!("URL:{url}"));
    if let Some(r) = rule {
        lines.push(format!("RRULE:{r}"));
    }
    if events::status(v) == "Cancelled" {
        lines.push("STATUS:CANCELLED".to_owned());
    }
    lines.push("END:VEVENT".to_owned());
    lines.push("END:VCALENDAR".to_owned());
    lines
        .iter()
        .map(|l| fold(l))
        .collect::<Vec<_>>()
        .join("\r\n")
        + "\r\n"
}

/// `icsFileName`: a file name every system takes.
pub fn ics_file_name(title: &str) -> String {
    let normal = title;
    let mut clean = String::new();
    let mut gap = false;
    for c in normal.chars() {
        if matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
            || (c as u32) < 0x20
            || c.is_whitespace()
        {
            gap = true;
        } else {
            if gap && !clean.is_empty() {
                clean.push('-');
            }
            gap = false;
            clean.push(c);
        }
    }
    let clean: String = clean.chars().take(60).collect();
    format!("{}.ics", if clean.is_empty() { "event" } else { &clean })
}

/// `addToCalendar`: the calendar file. (lane events) As the desktop app
/// saves any file: no dialog, straight into Downloads under a free name, then
/// opened in the system's calendar app (one press adds it there; the save
/// dialog was slow to come up and easy to miss).
pub fn save_ics(v: &Value, place: Option<String>, url: String, cx: &mut App) {
    let text = event_ics(v, place.as_deref(), &url);
    let name = ics_file_name(js(v, "title").unwrap_or_default());
    let dir = dirs::download_dir()
        .or_else(|| dirs::home_dir().map(|h| h.join("Downloads")))
        .unwrap_or_else(std::env::temp_dir);
    let _ = std::fs::create_dir_all(&dir);
    let saved = crate::media::download::place(&dir, &name).and_then(|(path, mut f)| {
        use std::io::Write as _;
        f.write_all(text.as_bytes()).map(|_| path)
    });
    match saved {
        Ok(path) => cx.open_with_system(&path),
        Err(e) => log::warn!("events: calendar file not saved: {e}"),
    }
}

// ---------------------------------------------------------------- cover

/// `EventCover`: the organiser's picture, or the drawn cover of this event.
/// `radius`: its frame's corners (GPUI clips children square; lane detailA).
pub fn event_cover(s: &AppState, v: &Value, radius: f32) -> AnyElement {
    let id = js(v, "_id").unwrap_or_default();
    match v
        .get("cover")
        .and_then(|c| kit::file_url_of(s, c, "event_covers"))
    {
        Some(url) => img(url)
            .size_full()
            .rounded(gpui::px(radius))
            .object_fit(ObjectFit::Cover)
            .bg(tok::bg_input())
            .into_any_element(),
        None => crate::ui::modals::events::drawn_cover(
            crate::ui::modals::events::cover_kind_for(id),
            true,
        )
        .rounded(gpui::px(radius))
        .into_any_element(),
    }
}

// ------------------------------------------------------------ the people

#[derive(Clone, Copy, PartialEq, Eq)]
enum Filter {
    Going,
    Waiting,
    Maybe,
    NotGoing,
}

impl Filter {
    fn api(self) -> &'static str {
        match self {
            Filter::Going => "Going",
            Filter::Waiting => "Waiting",
            Filter::Maybe => "Maybe",
            Filter::NotGoing => "NotGoing",
        }
    }
}

/// "Who is coming" and, for organisers, "Numbers" of one event.
pub struct EventPeople {
    state: Entity<AppState>,
    store: Entity<EventStore>,
    server: String,
    id: String,
    filter: Filter,
    people: Vec<Value>,
    next: Option<String>,
    loading: bool,
    error: Option<String>,
    needs_reason: bool,
    reason: Entity<InputState>,
    over_limit: Option<Value>,
    acting: Option<String>,
    request: u64,
    /// what the list was loaded for (event, filter, counts)
    loaded_key: Option<String>,
    stats: Option<Result<Value, String>>,
    stats_key: Option<String>,
}

fn counts_key(v: &Value) -> String {
    let c = v.get("counts");
    let n = |k: &str| {
        c.and_then(|c| c.get(k))
            .and_then(Value::as_u64)
            .unwrap_or(0)
    };
    format!(
        "{}:{}:{}:{}:{}",
        n("going"),
        n("waiting"),
        n("maybe"),
        n("not_going"),
        events::status(v)
    )
}

fn attendee_name(a: &Value) -> String {
    let u = a.get("user");
    u.and_then(|u| js(u, "display_name"))
        .or_else(|| u.and_then(|u| js(u, "username")))
        .unwrap_or_default()
        .to_owned()
}

impl EventPeople {
    pub fn new(
        state: Entity<AppState>,
        server: String,
        id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let store = events::shared_store(cx);
        cx.observe(&store, |_, _, cx| cx.notify()).detach();
        let reason = cx.new(|cx| InputState::new(window, cx).placeholder(t("Reason").into_owned()));
        cx.subscribe(&reason, |_, _, _: &InputEvent, cx| cx.notify())
            .detach();
        Self {
            state,
            store,
            server,
            id,
            filter: Filter::Going,
            people: vec![],
            next: None,
            loading: false,
            error: None,
            needs_reason: false,
            reason,
            over_limit: None,
            acting: None,
            request: 0,
            loaded_key: None,
            stats: None,
            stats_key: None,
        }
    }

    pub fn is_for(&self, server: &str, id: &str) -> bool {
        self.server == server && self.id == id
    }

    fn load(&mut self, more: bool, cx: &mut Context<Self>) {
        self.request += 1;
        let mine = self.request;
        self.loading = true;
        self.error = None;
        let after = if more { self.next.clone() } else { None };
        let (server, event, answer) = (self.server.clone(), self.id.clone(), self.filter.api());
        let reason = self.reason.read(cx).value().trim().to_owned();
        let reason = (!reason.is_empty()).then_some(reason);
        let filter = self.filter;
        let st = self.state.clone();
        let Some(api) = self.state.read(cx).api.clone() else {
            return;
        };
        cx.spawn(
            async move |this: WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
                let r = flat(
                    crate::runtime::run(async move {
                        api.event_attendees(&server, &event, answer, after.as_deref(), reason)
                            .await
                    })
                    .await,
                );
                let _ = this.update(cx, |this, cx| {
                    if mine != this.request {
                        return;
                    }
                    this.loading = false;
                    match r {
                        Ok(page) => {
                            this.needs_reason = false;
                            let list: Vec<Value> = page
                                .get("attendees")
                                .and_then(Value::as_array)
                                .cloned()
                                .unwrap_or_default();
                            st.update(cx, |s, _| {
                                for a in &list {
                                    if let Some(u) = a.get("user") {
                                        kit::keep_users(s, &json!({ "users": [u] }));
                                    }
                                }
                            });
                            let mut all = if more {
                                std::mem::take(&mut this.people)
                            } else {
                                vec![]
                            };
                            all.extend(list);
                            if filter == Filter::Waiting {
                                all.sort_by(|a, b| {
                                    js(a, "since")
                                        .unwrap_or_default()
                                        .cmp(js(b, "since").unwrap_or_default())
                                });
                            }
                            this.people = all;
                            this.next = js(&page, "next").map(str::to_owned);
                        }
                        Err((Some(kind), _)) if kind == "ServerEventReasonRequired" => {
                            this.needs_reason = true;
                            this.people.clear();
                        }
                        Err((_, e)) => this.error = Some(e),
                    }
                    cx.notify();
                });
            },
        )
        .detach();
    }

    fn change(&mut self, attendee: Value, seat: bool, over: bool, cx: &mut Context<Self>) {
        if self.acting.is_some() {
            return;
        }
        let user = attendee
            .get("user")
            .and_then(|u| js(u, "_id"))
            .unwrap_or_default()
            .to_owned();
        self.acting = Some(user.clone());
        self.error = None;
        let (server, event, who) = (self.server.clone(), self.id.clone(), user.clone());
        let Some(api) = self.state.read(cx).api.clone() else {
            return;
        };
        cx.notify();
        cx.spawn(
            async move |this: WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
                let r = flat(
                    crate::runtime::run(async move {
                        let action = if seat {
                            EventAction::Seat {
                                user: who,
                                over_capacity: over,
                            }
                        } else {
                            EventAction::Unseat(who)
                        };
                        api.event_action(&server, &event, &action).await
                    })
                    .await,
                );
                let _ = this.update(cx, |this, cx| {
                    this.acting = None;
                    match r {
                        Ok(event) => {
                            this.over_limit = None;
                            if seat && event.get("_id").is_some() {
                                this.store.update(cx, |s, cx| {
                                    s.put(event, None, None);
                                    cx.notify();
                                });
                            }
                            this.load(false, cx);
                        }
                        Err((Some(kind), _)) if kind == "ServerEventOverCapacity" => {
                            this.over_limit = Some(attendee)
                        }
                        Err((_, e)) => this.error = Some(e),
                    }
                    cx.notify();
                });
            },
        )
        .detach();
    }

    fn load_stats(&mut self, cx: &mut Context<Self>) {
        let (server, event) = (self.server.clone(), self.id.clone());
        kit::load(
            &self.state,
            cx,
            move |api| async move { api.event_stats(&server, &event).await },
            |this: &mut Self, r, cx| {
                this.stats = Some(r);
                cx.notify();
            },
        );
    }

    /// `People`: the answers as tabs with their counts, then the people.
    fn render_people(&mut self, v: &Value, organiser: bool, cx: &mut Context<Self>) -> AnyElement {
        let p = crate::ui::colors(cx);
        let key = format!("{}:{}", self.filter.api(), counts_key(v));
        if self.loaded_key.as_deref() != Some(key.as_str()) {
            self.loaded_key = Some(key);
            self.load(false, cx);
        }
        let this = cx.entity().downgrade();
        let counts = v.get("counts");
        let n = |k: &str| {
            counts
                .and_then(|c| c.get(k))
                .and_then(Value::as_u64)
                .unwrap_or(0)
        };
        let mut filters = vec![(
            Filter::Going,
            t_ctx("event answer", "Going").into_owned(),
            n("going"),
        )];
        if n("waiting") > 0 || self.filter == Filter::Waiting {
            filters.push((Filter::Waiting, t("Waiting").into_owned(), n("waiting")));
        }
        filters.push((
            Filter::Maybe,
            t_ctx("event answer", "Maybe").into_owned(),
            n("maybe"),
        ));
        if organiser {
            filters.push((
                Filter::NotGoing,
                t_ctx("event answer", "Can't go").into_owned(),
                n("not_going"),
            ));
        }
        let mut tabs = hrow().flex_wrap().gap(px(6.));
        for (f, label, count) in filters {
            let active = self.filter == f;
            let this = this.clone();
            tabs = tabs.child(
                hrow()
                    .id(SharedString::from(format!("event-people-{}", f.api())))
                    .h(px(30.))
                    .px(px(10.))
                    .gap(px(6.))
                    .items_center()
                    .rounded(px(999.))
                    .cursor_pointer()
                    .text_size(px(13.))
                    .border_1()
                    .when(active, |d| {
                        d.bg(tok::accent().opacity(0.16))
                            .border_color(tok::accent())
                            .text_color(tok::fg_primary())
                    })
                    .when(!active, |d| {
                        d.border_color(tok::border_soft())
                            .text_color(tok::fg_secondary())
                            .hover(|d| d.bg(tok::nav_hover()))
                    })
                    .on_click(move |_, _, cx| {
                        let _ = this.update(cx, |v, cx| {
                            v.filter = f;
                            v.people.clear();
                            v.next = None;
                            cx.notify();
                        });
                    })
                    .child(label)
                    .child(div().font_weight(FontWeight::BOLD).child(count.to_string())),
            );
        }
        let mut panel = v_flex().p(px(16.)).gap(px(12.)).child(tabs);
        if self.needs_reason {
            let ready = !self.reason.read(cx).value().trim().is_empty() && !self.loading;
            let this = this.clone();
            panel = panel
                .child(super::note(
                    t("This event is private and you are not one of its organisers. Write why you need its list of people; your access is noted in the audit log.")
                        .into_owned(),
                ))
                .child(crate::ui::kit::TextField::new("event-reason", &self.reason))
                .child(div().child(
                    parts::button(&p, "event-people-reason", t("Show the list").into_owned(), Variant::Tonal)
                        .when(!ready, |d| d.opacity(0.5))
                        .on_click(move |_, _, cx| {
                            if ready {
                                let _ = this.update(cx, |v, cx| v.load(false, cx));
                            }
                        }),
                ));
        }
        if let Some(a) = self.over_limit.clone() {
            let name = attendee_name(&a);
            let cap = v.get("capacity").and_then(Value::as_u64).unwrap_or(0);
            let (t1, t2) = (this.clone(), this.clone());
            panel = panel.child(
                v_flex()
                    .gap(px(8.))
                    .p(px(12.))
                    .rounded(px(12.))
                    .border_1()
                    .border_color(tok::warning())
                    .child(div().font_weight(FontWeight::BOLD).child(crate::ui::dir_text::says_line(crate::ui::tf("Seat {0} past the limit?", &[name.as_str().into()]))))
                    .child(super::note(crate::ui::tf(
                        "All {0} seats are taken. The event then shows as over its limit, and the audit log notes it under your name.",
                        &[cap.into()],
                    )))
                    .child(
                        hrow()
                            .gap(px(8.))
                            .child(parts::button(&p, "event-over-capacity-confirm", t("Seat past the limit").into_owned(), Variant::Filled).on_click(
                                move |_, _, cx| {
                                    let a = a.clone();
                                    let _ = t1.update(cx, |v, cx| v.change(a, true, true, cx));
                                },
                            ))
                            .child(parts::button(&p, "event-over-capacity-cancel", t("Cancel").into_owned(), Variant::Text).on_click(move |_, _, cx| {
                                let _ = t2.update(cx, |v, cx| {
                                    v.over_limit = None;
                                    cx.notify();
                                });
                            })),
                    ),
            );
        }
        if self.people.is_empty() && !self.loading && !self.needs_reason && self.error.is_none() {
            panel = panel.child(super::note(t("Nobody yet.").into_owned()));
        }
        let s = self.state.read(cx);
        let mut list = v_flex();
        for (i, a) in self.people.iter().enumerate() {
            let user = a
                .get("user")
                .and_then(|u| js(u, "_id"))
                .unwrap_or_default()
                .to_owned();
            let known = s.store.display_name(&user, Some(&self.server));
            let name = if known.is_empty() || known == user {
                attendee_name(a)
            } else {
                known
            };
            // no picture of their own: the default one, as everywhere else
            let url = a
                .get("user")
                .and_then(|u| u.get("avatar"))
                .and_then(|f| kit::file_url_of(s, f, "avatars"))
                .or_else(|| crate::ui::avatar::user_avatar(s, &user, Some(&self.server)));
            let busy = self.acting.as_deref() == Some(user.as_str());
            let mut actions = hrow().gap(px(4.));
            if organiser {
                if self.filter == Filter::Waiting {
                    let (this, a) = (this.clone(), a.clone());
                    actions = actions.child(
                        parts::icon_button(
                            &p,
                            SharedString::from(format!("event-person-seat-{user}")),
                            L::Ticket,
                            "",
                            Variant::Text,
                        )
                        .when(busy, |d| d.opacity(0.5))
                        .on_click(move |_, _, cx| {
                            let a = a.clone();
                            let _ = this.update(cx, |v, cx| v.change(a, true, false, cx));
                        }),
                    );
                }
                let (this, a) = (this.clone(), a.clone());
                actions = actions.child(
                    parts::icon_button(
                        &p,
                        SharedString::from(format!("event-person-remove-{user}")),
                        L::UserMinus,
                        "",
                        Variant::Text,
                    )
                    .when(busy, |d| d.opacity(0.5))
                    .on_click(move |_, _, cx| {
                        let a = a.clone();
                        let _ = this.update(cx, |v, cx| v.change(a, false, false, cx));
                    }),
                );
            }
            list = list.child(
                hrow()
                    .gap(px(12.))
                    .items_center()
                    .px(px(16.))
                    .py(px(8.))
                    .border_t_1()
                    .border_color(tok::border_subtle())
                    .child(
                        crate::ui::people::opens_profile(
                            SharedString::from(format!("event-person-{user}")),
                            &self.state,
                            &user,
                            Some(&self.server),
                            hrow()
                                .gap(px(12.))
                                .items_center()
                                .child(crate::ui::profile::worn::around(
                                    s,
                                    &user,
                                    36.,
                                    "event-person",
                                    crate::ui::avatar::avatar(url, 36., &p, None)
                                        .into_any_element(),
                                    cx,
                                ))
                                .child(
                                    v_flex()
                                        .flex_1()
                                        .min_w_0()
                                        .child(crate::ui::profile::name_style::name_in_look(
                                            name.clone(),
                                            crate::ui::profile::name_style::member_look(
                                                s,
                                                Some(&self.server),
                                                &user,
                                            ),
                                            14.,
                                            20.,
                                            FontWeight::SEMIBOLD,
                                            tok::fg_primary(),
                                        ))
                                        .when(self.filter == Filter::Waiting, |d| {
                                            d.child(
                                                div()
                                                    .text_size(px(12.))
                                                    .text_color(tok::fg_secondary())
                                                    .child(crate::ui::dir_text::says_line(
                                                        crate::ui::tf(
                                                            "Number {0} in line",
                                                            &[(i + 1).into()],
                                                        ),
                                                    )),
                                            )
                                        }),
                                ),
                        )
                        .flex_1(),
                    )
                    .child(actions),
            );
        }
        let more = self.next.is_some().then(|| {
            let this = this.clone();
            row("event-people-more", t("Show more").into_owned())
                .icon(L::ChevronDown)
                .on_click(move |_, cx| {
                    let _ = this.update(cx, |v, cx| v.load(true, cx));
                })
        });
        let error = self.error.clone().map(|e| {
            div()
                .px(px(16.))
                .py(px(8.))
                .text_size(px(13.))
                .text_color(tok::danger())
                .child(e)
        });
        let mut sec = section(String::new()).child(panel).child(list);
        if let Some(m) = more {
            sec = sec.row(m);
        }
        sec.children_opt(error).render(&p)
    }

    /// `EventStats`
    fn render_stats(&mut self, v: &Value, cx: &mut Context<Self>) -> AnyElement {
        let p = crate::ui::colors(cx);
        let key = counts_key(v);
        if self.stats_key.as_deref() != Some(key.as_str()) {
            self.stats_key = Some(key);
            self.load_stats(cx);
        }
        let value = |s: String| {
            div()
                .text_size(px(15.))
                .font_weight(FontWeight(650.))
                .text_color(tok::fg_primary())
                .child(s)
        };
        match &self.stats {
            Some(Ok(now)) if now.get("counts").is_some() => {
                let c = &now["counts"];
                let n = |k: &str| c.get(k).and_then(Value::as_u64).unwrap_or(0);
                let answered = n("going") + n("maybe") + n("not_going") + n("waiting");
                let capacity = now
                    .get("capacity")
                    .and_then(Value::as_u64)
                    .filter(|c| *c > 0);
                let mut rows: Vec<Row> = vec![
                    row("event-stats-answered", t("Answers").into_owned())
                        .icon_el(kit::icon("chat-circle", 20., tok::icon_neutral()))
                        .control(value(answered.to_string())),
                    row(
                        "event-stats-going",
                        t_ctx("event answer", "Going").into_owned(),
                    )
                    .icon(L::Hand)
                    .control(value(n("going").to_string())),
                ];
                if let Some(cap) = capacity {
                    let fill = ((n("going") as f64 / cap as f64) * 100.).round() as u64;
                    rows.push(
                        row("event-stats-fill", t("Seats taken").into_owned())
                            .icon_el(kit::icon("users-three", 20., tok::icon_neutral()))
                            .control(value(format!("{fill}%"))),
                    );
                }
                if n("waiting") > 0 {
                    rows.push(
                        row("event-stats-waiting", t("Waiting").into_owned())
                            .icon(L::Clock)
                            .control(value(n("waiting").to_string())),
                    );
                }
                if let Some(present) = now.get("present_at_start").filter(|x| !x.is_null()) {
                    rows.push(
                        row("event-stats-voice", t("In voice at the start").into_owned())
                            .icon(L::Volume2)
                            .description(
                                t("Only the number is kept, never who it was.").into_owned(),
                            )
                            .control(value(present.as_u64().unwrap_or(0).to_string())),
                    );
                }
                let days: Vec<(String, u64, u64)> = now
                    .get("registrations")
                    .and_then(Value::as_array)
                    .map(|l| {
                        let skip = l.len().saturating_sub(14);
                        l.iter()
                            .skip(skip)
                            .map(|d| {
                                let g = |k: &str| d.get(k).and_then(Value::as_u64).unwrap_or(0);
                                (
                                    js(d, "day").unwrap_or_default().to_owned(),
                                    g("going") + g("maybe") + g("not_going"),
                                    g("going"),
                                )
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                let most = days.iter().map(|d| d.1).max().unwrap_or(1).max(1);
                let mut sec = section(t_ctx("scheduled events", "Numbers").into_owned()).rows(rows);
                if !days.is_empty() {
                    let mut chart = v_flex().p(px(16.)).gap(px(6.)).child(
                        div()
                            .text_size(px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tok::fg_secondary())
                            .child(t("Answers by day").into_owned()),
                    );
                    for (day, total, _) in days {
                        let label = chrono::NaiveDate::parse_from_str(&day, "%Y-%m-%d")
                            .map(|d| day_label(d))
                            .unwrap_or(day);
                        let width = ((total as f32 / most as f32) * 100.).max(4.);
                        chart = chart.child(
                            hrow()
                                .gap(px(8.))
                                .items_center()
                                .text_size(px(12.))
                                .child(
                                    div()
                                        .w(px(56.))
                                        .flex_none()
                                        .text_color(tok::fg_muted())
                                        .child(label),
                                )
                                .child(
                                    div()
                                        .from_start()
                                        .flex_1()
                                        .h(px(8.))
                                        .rounded(px(4.))
                                        .bg(tok::border_subtle())
                                        .child(
                                            div()
                                                .h_full()
                                                .w(gpui::relative(width / 100.))
                                                .rounded(px(4.))
                                                .bg(tok::accent()),
                                        ),
                                )
                                .child(
                                    div()
                                        .w(px(28.))
                                        .flex_none()
                                        .font_weight(FontWeight::BOLD)
                                        .child(total.to_string()),
                                ),
                        );
                    }
                    sec = sec.child(chart);
                }
                sec.render(&p)
            }
            Some(Err(e)) => {
                let this = cx.entity().downgrade();
                section(t_ctx("scheduled events", "Numbers").into_owned())
                    .child(
                        v_flex()
                            .p(px(16.))
                            .gap(px(8.))
                            .items_on_start()
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .text_color(tok::danger())
                                    .child(e.clone()),
                            )
                            .child(
                                parts::button(
                                    &p,
                                    "event-stats-retry",
                                    t("Try again").into_owned(),
                                    Variant::Tonal,
                                )
                                .on_click(move |_, _, cx| {
                                    let _ = this.update(cx, |v, cx| v.load_stats(cx));
                                }),
                            ),
                    )
                    .render(&p)
            }
            _ => section(t_ctx("scheduled events", "Numbers").into_owned())
                .child(
                    div()
                        .p(px(16.))
                        .child(super::note(t("Loading the numbers…").into_owned())),
                )
                .render(&p),
        }
    }
}

impl Render for EventPeople {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = crate::ui::colors(cx);
        let Some(v) = self.store.read(cx).get(&self.id).cloned() else {
            return div().into_any_element();
        };
        let s = self.state.read(cx);
        let organiser = self
            .store
            .read(cx)
            .is_organiser(&self.id)
            .unwrap_or_else(|| events::can_manage_events(s, &self.server));
        let mine = self.store.read(cx).answer_of(&self.id).cloned();
        let status = events::status(&v);
        let upcoming = status == "Scheduled" || status == "Active";
        let draft = status == "Draft";
        let removed = v.get("people_removed_at").is_some_and(|x| !x.is_null());
        let list_mode = js(&v, "attendee_list").unwrap_or("Everyone");
        let names_shown = !removed
            && (organiser
                || list_mode == "Everyone"
                || (list_mode == "Participants"
                    && mine.as_ref().is_some_and(|m| m.answer != "NotGoing")));
        let title = if upcoming || draft {
            t("Who is coming")
        } else {
            t("Who came")
        };
        let people = if removed {
            section(title.into_owned())
                .child(
                    div().p(px(16.)).child(super::note(
                        t("The names were removed 12 months after the event. The numbers stay.")
                            .into_owned(),
                    )),
                )
                .render(&p)
        } else if !names_shown {
            let text = if list_mode == "Participants" {
                t("Only the people taking part see the names.")
            } else {
                t("Only the organisers see the names.")
            };
            section(title.into_owned())
                .child(div().p(px(16.)).child(super::note(text.into_owned())))
                .render(&p)
        } else {
            let inner = self.render_people(&v, organiser, cx);
            v_flex()
                .gap(px(8.))
                .child(
                    div()
                        .px(px(4.))
                        .text_size(px(13.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(tok::fg_secondary())
                        .child(title.into_owned()),
                )
                .child(inner)
                .into_any_element()
        };
        let stats = (organiser && !draft).then(|| self.render_stats(&v, cx));
        v_flex()
            .w_full()
            .gap(px(24.))
            .child(people)
            .children(stats)
            .into_any_element()
    }
}

// ------------------------------------------------------------ sharing

/// `EventShare`: organisers: the share link and the invitation links.
pub struct EventShare {
    state: Entity<AppState>,
    store: Entity<EventStore>,
    server: String,
    id: String,
    busy: bool,
    error: Option<String>,
    copied: Option<String>,
    name: Entity<InputState>,
    /// the name typed differs from the saved one
    name_typed: bool,
    uses: SharedString,
    expires: SharedString,
    invitations: Option<Vec<Value>>,
    invitations_asked: bool,
}

impl EventShare {
    pub fn new(
        state: Entity<AppState>,
        server: String,
        id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let store = events::shared_store(cx);
        cx.observe(&store, |_, _, cx| cx.notify()).detach();
        let name = cx
            .new(|cx| InputState::new(window, cx).placeholder(t("Name in the link").into_owned()));
        cx.subscribe(&name, |this: &mut Self, _, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) {
                this.name_typed = true;
                cx.notify();
            }
        })
        .detach();
        Self {
            state,
            store,
            server,
            id,
            busy: false,
            error: None,
            copied: None,
            name,
            name_typed: false,
            uses: "0".into(),
            expires: "0".into(),
            invitations: None,
            invitations_asked: false,
        }
    }

    pub fn is_for(&self, server: &str, id: &str) -> bool {
        self.server == server && self.id == id
    }

    fn base(&self, cx: &App) -> String {
        app_origin(self.state.read(cx))
    }

    fn act(&mut self, action: EventAction, reload_invitations: bool, cx: &mut Context<Self>) {
        self.busy = true;
        self.error = None;
        cx.notify();
        let Some(api) = self.state.read(cx).api.clone() else {
            return;
        };
        let (server, event) = (self.server.clone(), self.id.clone());
        cx.spawn(
            async move |this: WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
                let r = flat(
                    crate::runtime::run(
                        async move { api.event_action(&server, &event, &action).await },
                    )
                    .await,
                );
                let _ = this.update(cx, |this, cx| {
                    this.busy = false;
                    match r {
                        Ok(event) => {
                            if event.get("_id").is_some() && event.get("title").is_some() {
                                this.store.update(cx, |s, cx| {
                                    s.put(event, None, Some(true));
                                    cx.notify();
                                });
                            }
                            if reload_invitations {
                                this.load_invitations(cx);
                            }
                        }
                        Err((_, e)) => this.error = Some(e),
                    }
                    cx.notify();
                });
            },
        )
        .detach();
    }

    fn set_link(&mut self, data: Value, cx: &mut Context<Self>) {
        self.act(EventAction::SetLink(data), false, cx);
    }

    fn load_invitations(&mut self, cx: &mut Context<Self>) {
        self.invitations_asked = true;
        let (server, event) = (self.server.clone(), self.id.clone());
        kit::load(
            &self.state,
            cx,
            move |api| async move { api.event_invitations(&server, &event).await },
            |this: &mut Self, r, cx| {
                match r {
                    Ok(v) => {
                        this.invitations = Some(
                            v.get("invitations")
                                .and_then(Value::as_array)
                                .cloned()
                                .unwrap_or_default(),
                        )
                    }
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }

    fn copy(&mut self, key: String, text: String, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.copied = Some(key.clone());
        cx.notify();
        cx.spawn(
            async move |this: WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(2500))
                    .await;
                let _ = this.update(cx, |this, cx| {
                    if this.copied.as_deref() == Some(key.as_str()) {
                        this.copied = None;
                        cx.notify();
                    }
                });
            },
        )
        .detach();
    }

    /// `until`: when an invitation link stops working.
    fn until(v: &Value) -> Option<String> {
        events::parse_ms(js(v, "expires_at")).map(|ms| events::fmt(ms, "%e %b %Y, %H:%M"))
    }
}

impl Render for EventShare {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = crate::ui::colors(cx);
        let Some(v) = self.store.read(cx).get(&self.id).cloned() else {
            return div().into_any_element();
        };
        let base = self.base(cx);
        let this = cx.entity().downgrade();
        let link = v.get("link").filter(|l| l.is_object()).cloned();
        let invited_only = js(&v, "visibility") == Some("Invited");
        if invited_only && !self.invitations_asked {
            self.load_invitations(cx);
        }
        let public_allowed = self
            .state
            .read(cx)
            .config
            .as_ref()
            .is_some_and(|c| c.feature("server_event_public_links"));

        let mut sharing = section(t_ctx("scheduled events", "Sharing").into_owned());
        match &link {
            None => {
                let this = this.clone();
                sharing = sharing.row(
                    row("event-link-make", t("Make a share link").into_owned())
                        .icon(L::Link)
                        .description(t("A short link that opens this event. Only people who can already see the event can open it.").into_owned())
                        .on_click(move |_, cx| {
                            let _ = this.update(cx, |v, cx| {
                                if !v.busy {
                                    v.set_link(json!({}), cx)
                                }
                            });
                        }),
                );
            }
            Some(l) => {
                let url = share_link(&base, l).unwrap_or_default();
                let saved_name = js(l, "name").unwrap_or_default().to_owned();
                if !self.name_typed && self.name.read(cx).value().as_ref() != saved_name.as_str() {
                    self.name
                        .update(cx, |s, cx| s.set_value(saved_name.clone(), window, cx));
                    self.name_typed = false;
                }
                let typed = self.name.read(cx).value().to_string();
                let can_save = !self.busy && typed != saved_name;
                let (t1, t2) = (this.clone(), this.clone());
                let copied = self.copied.as_deref() == Some("link");
                sharing = sharing.child(
                    v_flex()
                        .p(px(16.))
                        .gap(px(12.))
                        .child(
                            hrow()
                                .gap(px(8.))
                                .items_center()
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .overflow_hidden()
                                        .text_ellipsis()
                                        .whitespace_nowrap()
                                        .font_family(crate::ui::reading::code_font())
                                        .text_size(px(13.))
                                        .child(url.clone()),
                                )
                                .child(
                                    parts::icon_button(
                                        &p,
                                        "event-link-copy",
                                        L::Copy,
                                        if copied {
                                            t("Copied")
                                        } else {
                                            t_ctx("scheduled events", "Copy")
                                        }
                                        .into_owned(),
                                        Variant::Text,
                                    )
                                    .on_click(
                                        move |_, _, cx| {
                                            let url = url.clone();
                                            let _ = t1
                                                .update(cx, |v, cx| v.copy("link".into(), url, cx));
                                        },
                                    ),
                                ),
                        )
                        .child(
                            hrow()
                                .gap(px(8.))
                                .items_center()
                                .child(div().flex_1().child(crate::ui::kit::TextField::new(
                                    "event-link-name",
                                    &self.name,
                                )))
                                .child(
                                    parts::button(
                                        &p,
                                        "event-link-name-save",
                                        t_ctx("scheduled events", "Save").into_owned(),
                                        Variant::Tonal,
                                    )
                                    .when(!can_save, |d| d.opacity(0.5))
                                    .on_click(
                                        move |_, _, cx| {
                                            if can_save {
                                                let typed: String =
                                                    typed.chars().take(40).collect();
                                                let _ = t2.update(cx, |v, cx| {
                                                    v.name_typed = false;
                                                    v.set_link(json!({ "name": typed }), cx)
                                                });
                                            }
                                        },
                                    ),
                                ),
                        ),
                );
                if public_allowed && events::status(&v) != "Draft" {
                    let on = v.get("link_public").and_then(Value::as_bool) == Some(true);
                    let this = this.clone();
                    sharing = sharing.row(
                        row("event-link-public", t("People outside the server can open it").into_owned())
                            .icon(L::Globe)
                            .description(t("They see the title, the time, the cover and the server's name. Never who is coming.").into_owned())
                            .control(parts::toggle(&p, "event-link-public-toggle", on, move |value, _, cx| {
                                let _ = this.update(cx, |v, cx| v.set_link(json!({ "public": value }), cx));
                            })),
                    );
                }
                let this = this.clone();
                sharing = sharing.row(
                    row("event-link-remove", t("Remove the link").into_owned())
                        .icon(L::Ban)
                        .description(t("The link stops working at once.").into_owned())
                        .danger(true)
                        .on_click(move |_, cx| {
                            let _ = this.update(cx, |v, cx| {
                                if !v.busy {
                                    v.act(EventAction::RemoveLink, false, cx)
                                }
                            });
                        }),
                );
            }
        }

        let invitations = invited_only.then(|| {
            use crate::ui::kit::select::{Select, SelectOption};
            let list = self.invitations.clone().unwrap_or_default();
            let full = list.len() >= 10;
            let mut sec = section(t("Invitation links").into_owned()).description(
                t("A member of the server who opens one joins the invited people.").into_owned(),
            );
            for inv in &list {
                let code = js(inv, "code").unwrap_or_default().to_owned();
                let url = invitation_link(&base, &code);
                let uses = inv.get("uses").and_then(Value::as_u64).unwrap_or(0);
                let mut desc = match inv
                    .get("max_uses")
                    .and_then(Value::as_u64)
                    .filter(|m| *m > 0)
                {
                    Some(max) => crate::ui::tf("Used {0} of {1}", &[uses.into(), max.into()]),
                    None => crate::ui::tf(
                        "{0, plural, one {Used # time} other {Used # times}}",
                        &[uses.into()],
                    ),
                };
                if let Some(u) = Self::until(inv) {
                    desc = format!(
                        "{desc} · {}",
                        crate::ui::tf("until {0}", &[u.as_str().into()])
                    );
                }
                let (t1, t2) = (this.clone(), this.clone());
                let (c1, u1) = (code.clone(), url.clone());
                let copied = self.copied.as_deref() == Some(code.as_str());
                sec = sec.row(
                    row(
                        SharedString::from(format!("event-invitation-{code}")),
                        url.clone(),
                    )
                    .icon(L::Link)
                    .description(desc)
                    .control(
                        hrow()
                            .gap(px(4.))
                            .child(
                                parts::icon_button(
                                    &p,
                                    SharedString::from(format!("event-invitation-copy-{code}")),
                                    if copied { L::Check } else { L::Copy },
                                    "",
                                    Variant::Text,
                                )
                                .on_click(move |_, _, cx| {
                                    let (c, u) = (c1.clone(), u1.clone());
                                    let _ = t1.update(cx, |v, cx| v.copy(c, u, cx));
                                }),
                            )
                            .child(
                                parts::icon_button(
                                    &p,
                                    SharedString::from(format!("event-invitation-remove-{code}")),
                                    L::Trash,
                                    "",
                                    Variant::Text,
                                )
                                .on_click(move |_, _, cx| {
                                    let gone = code.clone();
                                    let _ = t2.update(cx, |v, cx| {
                                        if !v.busy {
                                            v.act(EventAction::RemoveInvitation(gone), true, cx)
                                        }
                                    });
                                }),
                            ),
                    ),
                );
            }
            let (tu, te, tm) = (this.clone(), this.clone(), this.clone());
            let uses = Select::new(
                "event-invitation-uses",
                Some(self.uses.clone()),
                vec![
                    SelectOption::new("0", t("No limit").into_owned()),
                    SelectOption::new("1", "1"),
                    SelectOption::new("5", "5"),
                    SelectOption::new("10", "10"),
                    SelectOption::new("25", "25"),
                    SelectOption::new("50", "50"),
                ],
            )
            .label(t("How many people").into_owned())
            .on_change(move |v, _, cx| {
                let _ = tu.update(cx, |s, cx| {
                    s.uses = v;
                    cx.notify();
                });
            });
            let expires = Select::new(
                "event-invitation-expires",
                Some(self.expires.clone()),
                vec![
                    SelectOption::new("0", t("Until the event").into_owned()),
                    SelectOption::new("3600", t("1 hour").into_owned()),
                    SelectOption::new("86400", t("1 day").into_owned()),
                    SelectOption::new("604800", t("7 days").into_owned()),
                ],
            )
            .label(t("Works for").into_owned())
            .on_change(move |v, _, cx| {
                let _ = te.update(cx, |s, cx| {
                    s.expires = v;
                    cx.notify();
                });
            });
            let (u, e) = (self.uses.clone(), self.expires.clone());
            let disabled = self.busy || full;
            sec.child(
                v_flex()
                    .p(px(16.))
                    .gap(px(12.))
                    .child(
                        hrow()
                            .gap(px(8.))
                            .items_end()
                            .child(div().flex_1().child(uses))
                            .child(div().flex_1().child(expires))
                            .child(
                                parts::icon_button(
                                    &p,
                                    "event-invitation-make",
                                    L::Plus,
                                    t("New invitation link").into_owned(),
                                    Variant::Tonal,
                                )
                                .when(disabled, |d| d.opacity(0.5))
                                .on_click(move |_, _, cx| {
                                    if disabled {
                                        return;
                                    }
                                    let mut body = json!({});
                                    if let Ok(n) = u.parse::<u64>()
                                        && n > 0
                                    {
                                        body["max_uses"] = json!(n);
                                    }
                                    if let Ok(n) = e.parse::<u64>()
                                        && n > 0
                                    {
                                        body["expires_in"] = json!(n);
                                    }
                                    let _ = tm.update(cx, |v, cx| {
                                        v.act(EventAction::CreateInvitation(body), true, cx)
                                    });
                                }),
                            ),
                    )
                    .when(full, |d| {
                        d.child(super::note(
                            t("An event has at most 10 invitation links.").into_owned(),
                        ))
                    }),
            )
            .render(&p)
        });

        let error = self
            .error
            .clone()
            .map(|e| div().text_size(px(13.)).text_color(tok::danger()).child(e));
        v_flex()
            .w_full()
            .gap(px(24.))
            .child(sharing.render(&p))
            .children(invitations)
            .children(error)
            .into_any_element()
    }
}

/// Section helper: add an optional child.
trait ChildrenOpt {
    fn children_opt(self, e: Option<impl IntoElement>) -> Self;
}

impl ChildrenOpt for parts::Section {
    fn children_opt(self, e: Option<impl IntoElement>) -> Self {
        match e {
            Some(e) => self.child(e),
            None => self,
        }
    }
}

/// `dayLabel`: a day of the numbers as "12 Nov".
fn day_label(d: chrono::NaiveDate) -> String {
    if zrzur_i18n::locale().code() == "zh-Hans" {
        return d.format("%-m月%-d日").to_string();
    }
    events::fmt(
        d.and_hms_opt(12, 0, 0)
            .map(|t| t.and_utc().timestamp_millis())
            .unwrap_or_default(),
        "%-d %b",
    )
}

/// A request run on the runtime: the value, or the error's type and text.
fn flat(
    r: anyhow::Result<Result<Value, zrzur_core::ApiError>>,
) -> Result<Value, (Option<String>, String)> {
    match r {
        Ok(Ok(v)) => Ok(v),
        Ok(Err(e)) => Err((e.kind(), e.to_string())),
        Err(e) => Err((None, e.to_string())),
    }
}

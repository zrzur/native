//! (lane setx) "Events" in Notifications, ported from the web's
//! `settings/user/notifications/EventNotices.tsx` with
//! `eventNoticeSwitches.ts`: four switches for event notices (reminders,
//! changes, invitations, a free seat), kept in the synced setting
//! `event_notices` (only the kinds turned off are stored). Shown only when
//! the server has `features.server_events`.

use gpui::{
    AnyElement, AnyView, App, AppContext, Context, Entity, IntoElement, ParentElement, Render,
    StatefulInteractiveElement, Styled, Window, div, px,
};
use gpui_kit_assets::IconName as L;
use serde_json::{Map, Value, json};
use zrzur_i18n::{t, t_ctx};

use super::parts::{self, Variant, row, row_button, section};
use super::setx_kit::start;
use crate::state::AppState;
use crate::ui::colors;

const KEY: &str = "event_notices";
const KINDS: [&str; 4] = ["reminders", "changes", "invitations", "seats"];

type Switches = [bool; 4];

fn parse(text: Option<&str>) -> Switches {
    let stored: Value = text
        .and_then(|t| serde_json::from_str(t).ok())
        .filter(Value::is_object)
        .unwrap_or(Value::Null);
    KINDS.map(|k| stored[k].as_bool() != Some(false))
}

fn serialize(s: &Switches) -> String {
    let off: Map<String, Value> = KINDS
        .iter()
        .zip(s)
        .filter(|(_, on)| !**on)
        .map(|(k, _)| (k.to_string(), json!(false)))
        .collect();
    Value::Object(off).to_string()
}

enum Data {
    Loading,
    Failed(String),
    Ready(Switches),
}

pub struct EventNotices {
    state: Entity<AppState>,
    data: Data,
    saved: Option<Switches>,
    error: Option<String>,
}

impl EventNotices {
    fn new(state: Entity<AppState>, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            state,
            data: Data::Loading,
            saved: None,
            error: None,
        };
        this.fetch(cx);
        this
    }

    fn fetch(&mut self, cx: &mut Context<Self>) {
        self.data = Data::Loading;
        crate::ui::api_call(
            &self.state,
            cx,
            |api| async move { api.fetch_settings(&[KEY]).await },
            |this: &mut Self, r, cx| {
                this.data = match r {
                    Ok(v) => {
                        let v = serde_json::to_value(v).unwrap_or(Value::Null);
                        Data::Ready(parse(v[KEY][1].as_str()))
                    }
                    Err(e) => Data::Failed(e),
                };
                cx.notify();
            },
        );
    }

    fn set(&mut self, i: usize, on: bool, cx: &mut Context<Self>) {
        let Data::Ready(current) = self.data else {
            return;
        };
        self.saved.get_or_insert(current);
        let mut next = current;
        next[i] = on;
        self.error = None;
        self.data = Data::Ready(next);
        let mut body = Map::new();
        body.insert(KEY.into(), Value::String(serialize(&next)));
        let ts = chrono::Utc::now().timestamp_millis();
        crate::ui::api_call(
            &self.state,
            cx,
            move |api| async move { api.set_settings(&body, Some(ts)).await },
            move |this: &mut Self, r, cx| {
                match r {
                    Ok(()) => this.saved = Some(next),
                    Err(e) => {
                        if let Some(s) = this.saved {
                            this.data = Data::Ready(s);
                        }
                        this.error = Some(e);
                    }
                }
                cx.notify();
            },
        );
        cx.notify();
    }
}

impl Render for EventNotices {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let enabled = self.state.read(cx).config.as_ref().is_some_and(|c| {
            c.features.get("server_events").and_then(Value::as_bool) == Some(true)
        });
        if !enabled {
            return div().into_any_element();
        }
        let title = t_ctx("notification settings", "Events");
        let problem = |e: &str| {
            start(
                div()
                    .px(px(16.))
                    .py(px(8.))
                    .text_size(px(13.))
                    .line_height(px(18.))
                    .text_color(p.danger),
            )
            .child(e.to_owned())
        };
        match &self.data {
            Data::Loading => div().into_any_element(),
            Data::Failed(e) => {
                let view = cx.entity().downgrade();
                section(title)
                    .row(row("ev-failed", e.clone()).icon(L::Calendar).control(
                        row_button(&p, "ev-retry", t("Try again"), Variant::Tonal).on_click(
                            move |_, _, cx| {
                                let _ = view.update(cx, |this, cx| {
                                    this.saved = None;
                                    this.fetch(cx);
                                });
                            },
                        ),
                    ))
                    .render(&p)
                    .into_any_element()
            }
            Data::Ready(sw) => {
                let rows: [(L, &str, &str); 4] = [
                    (
                        L::Clock,
                        "Reminders before an event",
                        "For events you are going to, or maybe going to.",
                    ),
                    (
                        L::Calendar,
                        "Changed or called off",
                        "When the time or place of an event you answered changes.",
                    ),
                    (
                        L::Users,
                        "Invitations to events",
                        "When an organiser invites you to an event.",
                    ),
                    (
                        L::Ticket,
                        "A seat came free for you",
                        "When you move up from the waiting list.",
                    ),
                ];
                let mut sec = section(title);
                for (i, (icon, name, line)) in rows.into_iter().enumerate() {
                    let on = sw[i];
                    let (a, b) = (cx.entity().downgrade(), cx.entity().downgrade());
                    sec = sec.row(
                        row(KINDS[i], t(name))
                            .icon(icon)
                            .description(t(line))
                            .on_click(move |_, cx| {
                                let _ = a.update(cx, |this, cx| this.set(i, !on, cx));
                            })
                            .control(parts::toggle(
                                &p,
                                format!("ev-t-{}", KINDS[i]),
                                on,
                                move |v, _, cx| {
                                    let _ = b.update(cx, |this, cx| this.set(i, v, cx));
                                },
                            )),
                    );
                }
                if let Some(e) = &self.error {
                    sec = sec.child(problem(e));
                }
                sec.render(&p).into_any_element()
            }
        }
    }
}

/// The "Events" section for the Notifications page.
pub fn element(state: &Entity<AppState>, window: &mut Window, cx: &mut App) -> AnyElement {
    let state = state.clone();
    let view = window.use_keyed_state("setx-event-notices", cx, move |_, cx| {
        cx.new(|cx| EventNotices::new(state, cx))
    });
    AnyView::from(view.read(cx).clone()).into_any_element()
}

/// The Notifications page with "Events" under it, as the web shows it
/// (`Notifications.tsx` ends with `<EventNotices />`).
pub struct NotificationsWithEvents {
    page: Entity<super::notifications::NotificationsPage>,
    events: Entity<EventNotices>,
}

impl NotificationsWithEvents {
    pub fn new(state: Entity<AppState>, cx: &mut Context<Self>) -> Self {
        Self {
            page: cx.new(super::notifications::NotificationsPage::new),
            events: cx.new(|cx| EventNotices::new(state, cx)),
        }
    }
}

impl Render for NotificationsWithEvents {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        parts::page()
            .child(self.page.clone())
            .child(self.events.clone())
    }
}

//! The events window (Maher 2026-12-22, as Discord's): what is running and
//! what comes next in this server, and the button that plans a new one. The
//! page behind it (`ui/pages/events.rs`) keeps the calendar, the past and
//! the drafts.

use gpui::{
    App, AppContext, Context, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    Render, SharedString, StatefulInteractiveElement, Styled, Subscription, Window, div,
    prelude::FluentBuilder, px,
};
use gpui_component::{WindowExt as _, v_flex};
use serde_json::Value;
use zrzur_core::permissions::{Permission, has, server_permissions};
use zrzur_i18n::{t, t_ctx};

use super::frame::{self, Frame, Size};
use crate::state::{AppState, Route, SettingsTarget};
use crate::ui::colors;
use crate::ui::dir_text::says;
use crate::ui::pages::events::{
    EventStore, event_card, event_hero, now_ms, prefetch, shared_store, status,
};
use crate::ui::settings::parts::{self, Variant, hrow, section, untitled};

/// Discord's window: 604 by 402
const WIDTH: u32 = 604;
const BODY: f32 = 324.;

pub fn open(window: &mut Window, cx: &mut App, state: &Entity<AppState>, server: &str) {
    prefetch(state, server, cx);
    let (st, sv) = (state.clone(), server.to_owned());
    let view = cx.new(|cx| {
        let store = shared_store(cx);
        let came_from = st.read(cx).route.clone();
        let subs = vec![
            cx.observe(&store, |_, _, cx| cx.notify()),
            // an event was opened, or the page: the window has done its part
            cx.observe_in(&st, window, |this: &mut EventsWindow, st, window, cx| {
                if !this.gone && st.read(cx).route != this.came_from {
                    this.gone = true;
                    window.close_dialog(cx);
                }
            }),
        ];
        EventsWindow {
            state: st,
            server: sv,
            store,
            came_from,
            gone: false,
            _subs: subs,
        }
    });
    frame::open(window, cx, Size::Px(WIDTH), false, view);
}

pub struct EventsWindow {
    state: Entity<AppState>,
    server: String,
    store: Entity<EventStore>,
    came_from: Route,
    gone: bool,
    _subs: Vec<Subscription>,
}

impl EventsWindow {
    fn plan(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.gone = true;
        window.close_dialog(cx);
        super::events::open_server_event_editor(window, cx, &self.state, &self.server, None);
    }

    fn page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.gone = true;
        window.close_dialog(cx);
        let route = Route::ServerEvents {
            server: self.server.clone(),
            event: None,
        };
        self.state.update(cx, |s, cx| s.navigate(route, cx));
    }

    fn roles(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.gone = true;
        window.close_dialog(cx);
        let target = SettingsTarget::Server {
            server: self.server.clone(),
            page: "roles".into(),
        };
        self.state.update(cx, |s, cx| s.open_settings(target, cx));
    }
}

impl Render for EventsWindow {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let s = self.state.read(cx);
        let perms = server_permissions(&s.store, &self.server);
        let (manage, roles) = (
            has(perms, Permission::ManageEvents),
            has(perms, Permission::ManageRole),
        );
        let store = self.store.read(cx);
        let now = now_ms();
        let events = store.for_server(&self.server);
        let (live, next): (Vec<&Value>, Vec<&Value>) = events
            .iter()
            .filter(|e| matches!(status(e), "Active" | "Scheduled"))
            .partition(|e| status(e) == "Active");
        let empty = live.is_empty() && next.is_empty();

        let mut list = v_flex().w_full().gap(px(24.));
        if !live.is_empty() {
            let rows = live
                .iter()
                .map(|e| event_hero(&self.state, e, now, cx))
                .collect::<Vec<_>>();
            list = list.child(
                section(t("Happening now").into_owned())
                    .rows(rows)
                    .render(&p),
            );
        }
        if !next.is_empty() {
            let rows = next
                .iter()
                .map(|e| event_card(&self.state, store, e, now, false, cx))
                .collect::<Vec<_>>();
            let part = if live.is_empty() {
                untitled()
            } else {
                section(t("Upcoming").into_owned())
            };
            list = list.child(part.rows(rows).render(&p));
        }

        let head = hrow()
            .w_full()
            .items_center()
            .gap(px(12.))
            .child(crate::ui::home_kit::icon("calendar", 24., p.fg_primary))
            .child(
                div()
                    .text_size(px(16.))
                    .line_height(px(20.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(p.header_primary)
                    .child(t_ctx("scheduled events", "Events").into_owned()),
            )
            .when(manage, |d| {
                d.child(
                    div()
                        .flex_none()
                        .w(px(1.))
                        .h(px(20.))
                        .mx(px(4.))
                        .bg(parts::border_subtle()),
                )
                .child(
                    parts::button(
                        &p,
                        "events-window-new",
                        t("Create event").into_owned(),
                        Variant::Filled,
                    )
                    .h(px(32.))
                    .px(px(12.))
                    .on_click(cx.listener(|this, _, window, cx| this.plan(window, cx))),
                )
            })
            .child(div().flex_1())
            // the close button floats over the end of a narrow row
            .when(super::event_parts::tight(), |d| {
                if crate::ui::is_rtl() {
                    d.flex_wrap().pl(px(36.))
                } else {
                    d.flex_wrap().pr(px(36.))
                }
            })
            .child(
                parts::button(
                    &p,
                    "events-window-all",
                    t("All events").into_owned(),
                    Variant::Text,
                )
                .h(px(32.))
                .px(px(8.))
                .on_click(cx.listener(|this, _, window, cx| this.page(window, cx))),
            );

        let words = |line: String| div().max_w(px(500.)).text_center().child(says(line));
        let nothing = v_flex()
            .w_full()
            .min_h(px(BODY))
            .items_center()
            .justify_center()
            .text_size(px(14.))
            .line_height(px(22.))
            .text_color(p.fg_primary)
            .child(
                div()
                    .mb(px(6.))
                    .text_center()
                    .text_size(px(24.))
                    .line_height(px(30.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(p.header_primary)
                    .child(says(t("There are no upcoming events."))),
            )
            .child(words(
                if manage {
                    t("Schedule an event for any planned activity in your server.")
                } else {
                    t("When the organisers plan something, it shows up here.")
                }
                .into_owned(),
            ))
            .when(manage && roles, |d| {
                d.child(words(
                    t("You can let other people create events.").into_owned(),
                ))
                .child(
                    div()
                        .id("events-window-roles")
                        .cursor_pointer()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.accent_text)
                        .hover(|d| d.underline())
                        .on_click(cx.listener(|this, _, window, cx| this.roles(window, cx)))
                        .child(SharedString::from(
                            t("Server settings > Roles").into_owned(),
                        )),
                )
            });

        Frame::new("events-window")
            .title_el(head)
            .max_height(560.)
            .child(if empty {
                nothing.into_any_element()
            } else {
                v_flex()
                    .w_full()
                    .min_h(px(BODY))
                    .child(list)
                    .into_any_element()
            })
    }
}

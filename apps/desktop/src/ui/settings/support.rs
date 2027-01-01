//! (lane routes) Contact support, ported from the web's
//! `settings/user/support/ContactSupport.tsx`: the page itself
//! (`ContactSupport`: "Write to support" and your tickets), a new ticket
//! (`NewTicketPage`, `support/new` and `support/new/feature`) and one
//! ticket (`TicketPage`, `support/<id>`: the talk, a reply, close or
//! reopen). Routes in `zrzur_core::routes_routes`.

#[allow(unused_imports)]
use crate::ui::kit::select::{SelectItem, SelectMenu}; // (lane controls) the app's one select
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use gpui::{
    AnyElement, AppContext, Context, Entity, FontWeight, IntoElement, ParentElement, Render,
    SharedString, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px,
};
use gpui_component::{
    input::{InputState, TextareaState},
    v_flex,
};
use gpui_kit_assets::IconName as L;
use serde_json::Value;
use zrzur_i18n::t;

use super::parts::{self, Variant, card_border, hrow, row, section, select, text, untitled};
use super::server::layout;
use super::setx_kit::{self as kit, Load, start};
use crate::state::{AppState, SettingsTarget};
use crate::ui::{colors, is_rtl};

const CATEGORIES: [&str; 6] = ["account", "billing", "safety", "bug", "feature", "other"];

/// `useCategoryName`
fn category_name(c: &str) -> String {
    match c {
        "account" => t("My account").into_owned(),
        "billing" => t("Payments and Feather").into_owned(),
        "safety" => t("Safety and reports").into_owned(),
        "bug" => t("Something isn't working").into_owned(),
        "feature" => t("An idea for Zrzur").into_owned(),
        "other" => t("Something else").into_owned(),
        // the server may send values this app does not know yet
        other => other.to_owned(),
    }
}

/// `useStatusName`
fn status_name(s: &str) -> String {
    match s {
        "Open" => t("Waiting for the team").into_owned(),
        "Answered" => t("Answered").into_owned(),
        "Closed" => t("Closed").into_owned(),
        other => other.to_owned(),
    }
}

/// `useDate`: `dateStyle: "medium"` (the day as the app writes dates).
fn date(v: &Value) -> String {
    kit::ms(v)
        .filter(|ms| *ms > 0)
        .map(kit::long_date)
        .unwrap_or_default()
}

/// Subjects of the tickets seen so far, by id (`subjects`): the page title
/// of a ticket names it by its subject.
fn subjects() -> &'static Mutex<HashMap<String, String>> {
    static S: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    S.get_or_init(Default::default)
}

/// (lane accounts) The ticket subjects seen belong to the account left.
pub fn forget_subjects() {
    if let Ok(mut s) = subjects().lock() {
        s.clear();
    }
}

fn remember(list: &[Value]) {
    if let Ok(mut s) = subjects().lock() {
        for tk in list {
            s.insert(
                kit::s(tk, "_id").to_owned(),
                kit::s(tk, "subject").to_owned(),
            );
        }
    }
}

/// `title()` of the pages under Contact support (`UserSettings.tsx`).
pub fn title(page: &str) -> Option<String> {
    match page {
        "support/new" => Some(t("Write to support").into_owned()),
        "support/new/feature" => Some(t("Suggest a feature").into_owned()),
        _ => {
            let id = page.strip_prefix("support/")?;
            let known = subjects()
                .lock()
                .ok()
                .and_then(|s| s.get(id).cloned())
                .filter(|s| !s.is_empty());
            Some(known.unwrap_or_else(|| t("Ticket").into_owned()))
        }
    }
}

/// Whether a user settings page is one of these.
pub fn is_support(page: &str) -> bool {
    page == "support" || page.starts_with("support/")
}

/// The page for `support`, `support/new…` or `support/<id>`.
pub fn page(
    state: Entity<AppState>,
    page: &str,
    window: &mut Window,
    cx: &mut gpui::App,
) -> gpui::AnyView {
    match page {
        "support" => cx.new(|cx| ContactSupport::new(state, cx)).into(),
        "support/new" => cx
            .new(|cx| NewTicket::new(state, "account", window, cx))
            .into(),
        "support/new/feature" => cx
            .new(|cx| NewTicket::new(state, "feature", window, cx))
            .into(),
        other => {
            let id = other
                .strip_prefix("support/")
                .unwrap_or_default()
                .to_owned();
            cx.new(|cx| TicketPage::new(state, id, window, cx)).into()
        }
    }
}

fn go(state: &Entity<AppState>, page: String, cx: &mut gpui::App) {
    state.update(cx, |s, cx| s.open_settings(SettingsTarget::User(page), cx));
}

/// `Pill` with the accent for an answered ticket.
fn status_pill(p: &crate::theme::Palette, status: &str) -> AnyElement {
    kit::pill(
        p,
        status_name(status),
        (status == "Answered").then_some(p.accent),
    )
}

// ------------------------------------------------------------ the page

pub struct ContactSupport {
    state: Entity<AppState>,
    tickets: Load,
}

impl ContactSupport {
    fn new(state: Entity<AppState>, cx: &mut Context<Self>) -> Self {
        kit::load(
            &state,
            cx,
            |api| async move { api.support_tickets().await },
            |this: &mut Self, l| {
                if let Load::Ready(Value::Array(list)) = &l {
                    remember(list);
                }
                this.tickets = l;
            },
        );
        Self {
            state,
            tickets: Load::Loading,
        }
    }
}

impl Render for ContactSupport {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let st = self.state.clone();
        let write = untitled().row(
            row("sup-write", t("Write to support"))
                .icon(L::Headset)
                .description(t("Ask the Zrzur team about your account, payments, safety or anything else. We answer here."))
                .navigational()
                .on_click(move |_, cx| go(&st, "support/new".into(), cx)),
        );
        let mut list = section(t("Your tickets"));
        match &self.tickets {
            Load::Failed(_) => {
                list = list.row(
                    row(
                        "sup-failed",
                        t("Your tickets couldn't be loaded. Try again later."),
                    )
                    .icon(L::TriangleAlert),
                );
            }
            Load::Loading => list = list.row(row("sup-none", t("Loading…")).icon(L::Inbox)),
            Load::Ready(v) => {
                let items = v.as_array().cloned().unwrap_or_default();
                if items.is_empty() {
                    list = list.row(
                        row("sup-none", t("You haven't written to support yet.")).icon(L::Inbox),
                    );
                }
                for tk in items {
                    let id = kit::s(&tk, "_id").to_owned();
                    let st = self.state.clone();
                    let to = format!("support/{id}");
                    list = list.row(
                        row(
                            SharedString::from(format!("sup-{id}")),
                            kit::s(&tk, "subject").to_owned(),
                        )
                        .icon(L::MessageSquareText)
                        .description(format!(
                            "{} · {}",
                            category_name(kit::s(&tk, "category")),
                            date(&tk["updated_at"])
                        ))
                        .control(status_pill(&p, kit::s(&tk, "status")))
                        .navigational()
                        .on_click(move |_, cx| go(&st, to.clone(), cx)),
                    );
                }
            }
        }
        parts::page().child(write.render(&p)).child(list.render(&p))
    }
}

// ------------------------------------------------------- a new ticket

/// A text area with its label (`TextField rows`).
fn area_field(
    p: &crate::theme::Palette,
    label: String,
    state: &Entity<TextareaState>,
    window: &Window,
    cx: &gpui::App,
) -> AnyElement {
    v_flex()
        .w_full()
        .gap(px(8.))
        .child(start(text(
            label,
            13.,
            20.,
            FontWeight::SEMIBOLD,
            p.fg_secondary,
        )))
        .child(crate::ui::kit::text_field::textarea_field(
            ("ta", (state).entity_id()),
            state,
            crate::ui::kit::text_field::FieldLook::default(),
            window,
            cx,
        ))
        .into_any_element()
}

/// The page's buttons in one row at its end, the main one last (`Actions`).
fn actions() -> gpui::Div {
    hrow()
        .w_full()
        .map(crate::ui::kit::justify_row_end)
        .items_center()
        .gap(px(8.))
}

fn error_line(p: &crate::theme::Palette, e: &str) -> AnyElement {
    start(
        div()
            .w_full()
            .text_size(px(13.))
            .line_height(px(18.))
            .text_color(p.danger),
    )
    .child(e.to_owned())
    .into_any_element()
}

pub struct NewTicket {
    state: Entity<AppState>,
    category: &'static str,
    subject: Entity<InputState>,
    body: Entity<TextareaState>,
    busy: bool,
    error: Option<String>,
}

impl NewTicket {
    fn new(
        state: Entity<AppState>,
        category: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let subject = cx.new(|cx| InputState::new(window, cx));
        let body = cx.new(|cx| {
            TextareaState::new(window, cx)
                .spell_checker(crate::ui::spellcheck::checker())
                .rows(6)
        });
        cx.observe(&subject, |_, _, cx| cx.notify()).detach();
        cx.observe(&body, |_, _, cx| cx.notify()).detach();
        Self {
            state,
            category,
            subject,
            body,
            busy: false,
            error: None,
        }
    }

    fn values(&self, cx: &gpui::App) -> (String, String) {
        let subject: String = self
            .subject
            .read(cx)
            .value()
            .trim()
            .chars()
            .take(120)
            .collect();
        let body: String = self
            .body
            .read(cx)
            .value()
            .trim()
            .chars()
            .take(4000)
            .collect();
        (subject, body)
    }

    fn ready(&self, cx: &gpui::App) -> bool {
        let (s, b) = self.values(cx);
        !s.is_empty() && !b.is_empty()
    }

    fn submit(&mut self, cx: &mut Context<Self>) {
        if !self.ready(cx) || self.busy {
            return;
        }
        let (subject, body) = self.values(cx);
        let category = self.category;
        self.busy = true;
        self.error = None;
        cx.notify();
        crate::ui::api_call(
            &self.state,
            cx,
            move |api| async move { api.support_ticket_create(category, &subject, &body).await },
            |this: &mut Self, r, cx| {
                this.busy = false;
                match r {
                    Ok(tk) => {
                        remember(std::slice::from_ref(&tk));
                        let id = kit::s(&tk, "_id").to_owned();
                        go(&this.state, format!("support/{id}"), cx);
                    }
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }
}

impl Render for NewTicket {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let view = cx.entity().downgrade();
        let current = self.category;
        let about = select(
            &p,
            "sup-category",
            category_name(current),
            240.,
            move |mut menu, _, _| {
                for c in CATEGORIES {
                    let v = view.clone();
                    menu = menu.item(
                        SelectItem::new(category_name(c))
                            .checked(current == c)
                            .on_click(move |_, _, cx| {
                                let _ = v.update(cx, |this, cx| {
                                    this.category = c;
                                    cx.notify();
                                });
                            }),
                    );
                }
                menu
            },
        );
        let about = untitled().row(row("sup-about", t("About")).icon(L::Headset).control(about));
        let form = untitled().child(
            layout::form_panel()
                .child(layout::field(
                    &p,
                    "sup-subject",
                    Some(t("Subject").into_owned().into()),
                    &self.subject,
                    Some(120),
                    window,
                    cx,
                ))
                .child(area_field(
                    &p,
                    t("Your message").into_owned(),
                    &self.body,
                    window,
                    cx,
                )),
        );
        let ready = self.ready(cx) && !self.busy;
        let st = self.state.clone();
        let send_view = cx.entity().downgrade();
        let buttons = actions()
            .child(
                parts::button(&p, "sup-cancel", t("Cancel"), Variant::Text)
                    .h(px(36.))
                    .px(px(16.))
                    .on_click(move |_, _, cx| go(&st, "support".into(), cx)),
            )
            .child(
                parts::button(
                    &p,
                    "sup-send",
                    if self.busy {
                        t("Sending…")
                    } else {
                        t("Send")
                    },
                    Variant::Filled,
                )
                .h(px(36.))
                .px(px(16.))
                .when(!ready, |d| d.opacity(0.5))
                .when(ready, |d| {
                    d.on_click(move |_, _, cx| {
                        let _ = send_view.update(cx, |this, cx| this.submit(cx));
                    })
                }),
            );
        parts::page()
            .child(about.render(&p))
            .child(form.render(&p))
            .when_some(self.error.clone(), |d, e| d.child(error_line(&p, &e)))
            .child(buttons)
    }
}

// --------------------------------------------------------- one ticket

pub struct TicketPage {
    state: Entity<AppState>,
    id: String,
    ticket: Load,
    body: Entity<TextareaState>,
    /// the running action: "send", "close" or "reopen"
    busy: Option<&'static str>,
    error: Option<String>,
    clear: bool,
}

impl TicketPage {
    fn new(
        state: Entity<AppState>,
        id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let body = cx.new(|cx| {
            TextareaState::new(window, cx)
                .spell_checker(crate::ui::spellcheck::checker())
                .rows(3)
        });
        cx.observe(&body, |_, _, cx| cx.notify()).detach();
        let tid = id.clone();
        kit::load(
            &state,
            cx,
            move |api| async move { api.support_ticket(&tid).await },
            |this: &mut Self, l| {
                if let Load::Ready(tk) = &l {
                    remember(std::slice::from_ref(tk));
                }
                this.ticket = l;
            },
        );
        Self {
            state,
            id,
            ticket: Load::Loading,
            body,
            busy: None,
            error: None,
            clear: false,
        }
    }

    fn run(&mut self, key: &'static str, cx: &mut Context<Self>) {
        if self.busy.is_some() {
            return;
        }
        let id = self.id.clone();
        let body: String = self
            .body
            .read(cx)
            .value()
            .trim()
            .chars()
            .take(4000)
            .collect();
        if key == "send" && body.is_empty() {
            return;
        }
        self.busy = Some(key);
        self.error = None;
        cx.notify();
        crate::ui::api_call(
            &self.state,
            cx,
            move |api| async move {
                match key {
                    "send" => api.support_ticket_reply(&id, &body).await,
                    "reopen" => api.support_ticket_state(&id, true).await,
                    _ => api.support_ticket_state(&id, false).await,
                }
            },
            move |this: &mut Self, r, cx| {
                this.busy = None;
                match r {
                    Ok(tk) => {
                        this.ticket = Load::Ready(tk);
                        if key == "send" {
                            this.clear = true;
                        }
                    }
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }

    /// `Talk`: one box per message; the team's answers on the accent wash
    /// with a 3px accent bar on the start side.
    fn talk(&self, p: &crate::theme::Palette, messages: &[Value]) -> AnyElement {
        let rtl = is_rtl();
        let mut list = v_flex().w_full().gap(px(8.));
        for m in messages {
            let staff = m["staff"].as_bool() == Some(true);
            let who = if staff { t("Zrzur support") } else { t("You") };
            let meta = format!("{} · {}", who, date(&m["created_at"]));
            let body = kit::s(m, "body").to_owned();
            list = list.child(
                v_flex()
                    .w_full()
                    .min_w_0()
                    .px(px(16.))
                    .py(px(12.))
                    .rounded(px(12.))
                    .border_1()
                    .border_color(card_border())
                    .bg(p.card)
                    .when(staff, |d| {
                        let d = d.bg(p.accent.opacity(0.10)).border_color(p.accent);
                        // only the start edge carries the accent, 3px
                        if rtl {
                            d.border_r(px(3.))
                        } else {
                            d.border_l(px(3.))
                        }
                    })
                    .child(start(text(meta, 12., 16., FontWeight::MEDIUM, p.fg_muted)))
                    .child(
                        crate::ui::home_kit::auto_dir(&body)
                            .mt(px(4.))
                            .w_full()
                            .text_size(px(14.))
                            .line_height(px(20.))
                            .text_color(p.fg_primary),
                    ),
            );
        }
        list.into_any_element()
    }
}

impl Render for TicketPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if std::mem::take(&mut self.clear) {
            self.body.update(cx, |s, cx| s.set_value("", window, cx));
        }
        let p = colors(cx);
        let tk = match &self.ticket {
            Load::Loading => return parts::page().child(kit::progress(&p)),
            Load::Failed(e) => return parts::page().child(error_line(&p, e)),
            Load::Ready(v) => v.clone(),
        };
        let status = kit::s(&tk, "status").to_owned();
        let can_reply = tk["can_reply"].as_bool() == Some(true);
        let head = untitled().row(
            row("sup-head", category_name(kit::s(&tk, "category")))
                .icon(L::Headset)
                .description(date(&tk["updated_at"]))
                .control(status_pill(&p, &status)),
        );
        let messages = tk["messages"].as_array().cloned().unwrap_or_default();
        let mut page = parts::page()
            .child(head.render(&p))
            .child(self.talk(&p, &messages));
        if can_reply {
            page = page.child(
                untitled()
                    .child(layout::form_panel().child(area_field(
                        &p,
                        t("Reply").into_owned(),
                        &self.body,
                        window,
                        cx,
                    )))
                    .render(&p),
            );
        } else {
            page = page.child(
                untitled()
                    .row(
                        row(
                            "sup-closed",
                            t("This ticket is closed. Write a new one if you still need help."),
                        )
                        .icon(L::Lock),
                    )
                    .render(&p),
            );
        }
        if let Some(e) = &self.error {
            page = page.child(error_line(&p, e));
        }
        let idle = self.busy.is_none();
        let view = cx.entity().downgrade();
        let state_button = if status == "Closed" {
            let v = view.clone();
            parts::button(&p, "sup-reopen", t("Reopen"), Variant::Tonal).on_click(
                move |_, _, cx| {
                    let _ = v.update(cx, |this, cx| this.run("reopen", cx));
                },
            )
        } else {
            let v = view.clone();
            parts::button(&p, "sup-close", t("My problem is solved"), Variant::Text).on_click(
                move |_, _, cx| {
                    let _ = v.update(cx, |this, cx| this.run("close", cx));
                },
            )
        };
        let mut buttons = actions().child(
            state_button
                .h(px(36.))
                .px(px(16.))
                .when(!idle, |d| d.opacity(0.5)),
        );
        if can_reply {
            let has_body = !self.body.read(cx).value().trim().is_empty();
            let v = view.clone();
            buttons = buttons.child(
                parts::button(
                    &p,
                    "sup-reply",
                    if self.busy == Some("send") {
                        t("Sending…")
                    } else {
                        t("Send reply")
                    },
                    Variant::Filled,
                )
                .h(px(36.))
                .px(px(16.))
                .when(!(has_body && idle), |d| d.opacity(0.5))
                .on_click(move |_, _, cx| {
                    let _ = v.update(cx, |this, cx| this.run("send", cx));
                }),
            );
        }
        page.child(buttons)
    }
}

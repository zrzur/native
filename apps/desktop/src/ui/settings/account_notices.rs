//! (lane setx) The account notices of `settings/user/account/`:
//! - [`change_requests`]: `ChangeRequests.tsx`, "Requests from Zrzur" in
//!   the Account page under the summary (`GET /users/@me/change-requests`,
//!   `POST /users/@me/change-requests/:id {accept}`); nothing when empty.
//! - [`username_notice`]: `UsernameNotice.tsx` + `usernameNoticeDue.ts`, the
//!   snackbar for an account that still has an old number tag, at most once
//!   a day per account on this device ("Choose username" opens
//!   `open_edit_username`).
//! - [`change_request_notice`]: `ChangeRequestNotice.tsx`, the snackbar
//!   "Zrzur asks you to agree to a change to your profile." with "Review"
//!   (Account page), checked now and every 15 minutes, each request once.
//!
//! Wiring: the two notices are called once after sign-in (see
//! native-test/WIRING-TODO.md, lane setx).

use std::collections::HashSet;
use std::time::Duration;

use gpui::{
    AnyElement, AnyView, App, AppContext, Context, Entity, IntoElement, ParentElement, Render,
    SharedString, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px,
};
use gpui_component::v_flex;
use serde_json::Value;
use zrzur_i18n::t;

use super::parts::{self, Variant, hrow, section};
use super::setx_kit::{self as kit, Load, start, tx};
use crate::state::{AppState, SettingsTarget};
use crate::ui::colors;
use crate::ui::kit::snackbar::{SnackbarItem, Snackbars};

const AGAIN_AFTER_MS: i64 = 24 * 60 * 60 * 1000;
const RECHECK: Duration = Duration::from_secs(15 * 60);

fn field(name: &str) -> String {
    match name {
        "Avatar" => t("Avatar").into_owned(),
        "ProfileBackground" => t("Profile banner").into_owned(),
        "DisplayName" => t("Display name").into_owned(),
        "Pronouns" => t("Pronouns").into_owned(),
        "StatusText" => t("Status text").into_owned(),
        "ProfileContent" => t("Bio").into_owned(),
        other => other.to_owned(),
    }
}

fn lines(r: &Value) -> Vec<String> {
    let c = &r["changes"];
    let mut out = vec![];
    for (key, label) in [
        ("display_name", t("Display name")),
        ("pronouns", t("Pronouns")),
        ("status_text", t("Status text")),
        ("bio", t("Bio")),
    ] {
        if let Some(v) = c[key].as_str().filter(|v| !v.is_empty()) {
            out.push(format!("{label}: {v}"));
        }
    }
    for f in c["remove"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
    {
        out.push(tx("Remove: {0}", &[&field(f)]));
    }
    out
}

pub struct ChangeRequests {
    state: Entity<AppState>,
    list: Load,
    busy: Option<String>,
    error: Option<String>,
}

impl ChangeRequests {
    fn new(state: Entity<AppState>, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            state,
            list: Load::Loading,
            busy: None,
            error: None,
        };
        this.refetch(cx);
        this
    }

    fn refetch(&mut self, cx: &mut Context<Self>) {
        kit::load(
            &self.state,
            cx,
            |api| async move { api.change_requests().await },
            |this: &mut Self, l| this.list = l,
        );
    }

    fn answer(&mut self, id: String, accept: bool, cx: &mut Context<Self>) {
        if self.busy.is_some() {
            return;
        }
        self.busy = Some(id.clone());
        self.error = None;
        crate::ui::api_call(
            &self.state,
            cx,
            move |api| async move { api.answer_change_request(&id, accept).await },
            |this: &mut Self, r, cx| {
                this.busy = None;
                if let Err(e) = r {
                    this.error = Some(e);
                }
                this.refetch(cx);
                cx.notify();
            },
        );
        cx.notify();
    }
}

impl Render for ChangeRequests {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let list = self
            .list
            .value()
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if list.is_empty() {
            return div().into_any_element();
        }
        let busy = self.busy.is_some();
        let mut sec = section(t("Requests from Zrzur")).description(t("Zrzur asks you to agree to these changes to your profile. Nothing changes unless you accept."));
        for r in &list {
            let id = kit::s(r, "_id").to_owned();
            let by = kit::ms(&r["expires_at"])
                .map(|ms| {
                    crate::ui::time::timestamp(ms / 1000, zrzur_markdown::TimestampStyle::ShortDate)
                })
                .unwrap_or_default();
            let (a, b) = (cx.entity().downgrade(), cx.entity().downgrade());
            let (ia, ib) = (id.clone(), id.clone());
            sec = sec.child(
                v_flex()
                    .gap(px(8.))
                    .p(px(16.))
                    .rounded(px(16.))
                    .bg(p.bg_input)
                    .text_size(px(14.))
                    .text_color(p.fg_primary)
                    .child(start(div()).child(kit::s(r, "reason").to_owned()))
                    .child(
                        v_flex().gap(px(2.)).children(
                            lines(r)
                                .into_iter()
                                .map(|l| start(div()).child(format!("• {l}"))),
                        ),
                    )
                    .child(
                        start(div().text_size(px(12.)).text_color(p.fg_muted)).child(
                            crate::ui::dir_text::says(tx(
                                "Answer by {0}. Without an answer, nothing changes.",
                                &[&by],
                            )),
                        ),
                    )
                    .child(
                        hrow()
                            .flex_wrap()
                            .gap(px(8.))
                            .child(
                                parts::button(
                                    &p,
                                    SharedString::from(format!("cr-yes-{id}")),
                                    t("Accept change"),
                                    Variant::Filled,
                                )
                                .when(busy, |d| d.opacity(0.5))
                                .on_click(move |_, _, cx| {
                                    let id = ia.clone();
                                    let _ = a.update(cx, |this, cx| this.answer(id, true, cx));
                                }),
                            )
                            .child(
                                parts::button(
                                    &p,
                                    SharedString::from(format!("cr-no-{id}")),
                                    t("Decline"),
                                    Variant::Tonal,
                                )
                                .when(busy, |d| d.opacity(0.5))
                                .on_click(move |_, _, cx| {
                                    let id = ib.clone();
                                    let _ = b.update(cx, |this, cx| this.answer(id, false, cx));
                                }),
                            ),
                    ),
            );
        }
        if let Some(e) = &self.error {
            sec = sec.child(
                start(
                    div()
                        .px(px(16.))
                        .pb(px(12.))
                        .text_size(px(13.))
                        .text_color(p.danger),
                )
                .child(e.clone()),
            );
        }
        // the page's own gap: with no requests nothing is left between its parts
        div()
            .w_full()
            .pt(px(32.))
            .child(sec.render(&p))
            .into_any_element()
    }
}

/// "Requests from Zrzur" for the Account page (kept across frames by the
/// window's keyed state; nothing while there are no requests).
pub fn change_requests(state: &Entity<AppState>, window: &mut Window, cx: &mut App) -> AnyElement {
    let state = state.clone();
    let view = window.use_keyed_state("setx-change-requests", cx, move |_, cx| {
        cx.new(|cx| ChangeRequests::new(state, cx))
    });
    AnyView::from(view.read(cx).clone()).into_any_element()
}

fn notice_file(user: &str) -> std::path::PathBuf {
    crate::session::data_dir()
        .join("state")
        .join(format!("username-notice-{user}.txt"))
}

/// `UsernameNotice`: once a day while the account keeps an old number tag.
pub fn username_notice(state: &Entity<AppState>, cx: &mut App) {
    let s = state.read(cx);
    let Some(me) = s.store.me() else { return };
    let tag = me.discriminator.clone();
    if me.bot.is_some() || tag.is_empty() || tag == "0000" {
        return;
    }
    let id = me.id.clone();
    let now = chrono::Utc::now().timestamp_millis();
    let last = std::fs::read_to_string(notice_file(&id))
        .ok()
        .and_then(|s| s.trim().parse::<i64>().ok())
        .unwrap_or(0);
    if now - last < AGAIN_AFTER_MS {
        return;
    }
    let path = notice_file(&id);
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(path, now.to_string());
    let st = state.clone();
    Snackbars::show(
        SnackbarItem::new(t("New: usernames no longer have a number tag. Choose the username that will be yours alone.").into_owned())
            .action(t("Choose username").into_owned(), move |window, cx| {
                let _ = crate::ui::modals::account::open_edit_username(window, cx, &st);
            })
            .closeable(),
        cx,
    );
}

/// `ChangeRequestNotice`: now and every 15 minutes, each request once.
pub fn change_request_notice(state: &Entity<AppState>, cx: &mut App) {
    // one checker at a time (a reconnect comes back here)
    static RUNNING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if RUNNING.swap(true, std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    let state = state.clone();
    cx.spawn(async move |cx| {
        let mut told: HashSet<String> = HashSet::new();
        loop {
            let api = cx.update(|cx| state.read(cx).api.clone());
            let Some(api) = api else { break };
            // (lane voicex) on the tokio runtime: awaited here directly it panicked
            // every app at sign-in ("no reactor running")
            if let Ok(Ok(Value::Array(list))) =
                crate::runtime::run(async move { api.change_requests().await }).await
            {
                let fresh: Vec<String> = list
                    .iter()
                    .map(|r| kit::s(r, "_id").to_owned())
                    .filter(|id| !id.is_empty() && !told.contains(id))
                    .collect();
                if !fresh.is_empty() {
                    told.extend(fresh);
                    let st = state.clone();
                    let _ = cx.update(|cx| {
                        Snackbars::show(
                            SnackbarItem::new(
                                t("Zrzur asks you to agree to a change to your profile.")
                                    .into_owned(),
                            )
                            .action(t("Review").into_owned(), move |_, cx| {
                                st.update(cx, |s, cx| {
                                    s.open_settings(SettingsTarget::User("account".into()), cx)
                                });
                            })
                            .closeable(),
                            cx,
                        );
                    });
                }
            }
            cx.background_executor().timer(RECHECK).await;
        }
        RUNNING.store(false, std::sync::atomic::Ordering::Relaxed);
    })
    .detach();
}

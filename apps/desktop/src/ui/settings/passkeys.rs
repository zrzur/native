//! (lane passkey) `Passkeys` of the web's `settings/user/Account.tsx`, the
//! last rows of Security: a header row ("Passkeys", Add) and one row per
//! passkey (key icon, its name, "Added {date}", Remove). Adding or removing
//! asks for the password or a code first (`mfaFlow`); adding then opens the
//! system's passkey dialog. Shown only where passkeys work
//! (`passkeysSupported()`), as on the web.

use gpui::{AppContext as _, Context, Entity, WeakEntity, Window, prelude::*};
use gpui_kit_assets::IconName as L;
use zrzur_core::routes_passkey::{PASSKEY_LIMIT, PasskeyInfo};
use zrzur_i18n::t;

use super::parts::{Row, Variant, row, row_button};
use crate::state::AppState;
use crate::ui::passkey_flow;

pub struct Passkeys {
    state: Entity<AppState>,
    /// `None` while the list loads
    list: Option<Vec<PasskeyInfo>>,
}

impl Passkeys {
    pub fn new(state: Entity<AppState>, cx: &mut Context<Self>) -> Self {
        let mut this = Self { state, list: None };
        if this.supported(cx) {
            this.refetch(cx);
        }
        this
    }

    fn app(&self, cx: &gpui::App) -> String {
        self.state
            .read(cx)
            .config
            .as_ref()
            .map(|c| c.app.clone())
            .unwrap_or_default()
    }

    /// The web's `passkeysSupported()`
    pub fn supported(&self, cx: &gpui::App) -> bool {
        passkey_flow::supported(&self.app(cx))
    }

    /// `GET /auth/passkey/`
    fn refetch(&mut self, cx: &mut Context<Self>) {
        crate::ui::api_call(
            &self.state,
            cx,
            |api| async move { api.passkeys().await },
            |this: &mut Self, r, cx| {
                this.list = Some(r.unwrap_or_default());
                cx.notify();
            },
        );
    }
}

fn snackbar(text: String, cx: &mut gpui::App) {
    crate::ui::kit::snackbar::Snackbars::show(
        crate::ui::kit::snackbar::SnackbarItem::new(text),
        cx,
    );
}

fn show_error(e: String, window: &mut Window, cx: &mut gpui::App) {
    crate::ui::modals::misc::open_error2(window, cx, None, e);
}

fn refresh(page: &WeakEntity<Passkeys>, cx: &mut gpui::App) {
    let _ = page.update(cx, |this, cx| this.refetch(cx));
}

/// `add`: a ticket, then the system dialog, then "Passkey added."
fn add(page: WeakEntity<Passkeys>, window: &mut Window, cx: &mut gpui::App) {
    let Some(entity) = page.upgrade() else { return };
    let state = entity.read(cx).state.clone();
    let app = entity.read(cx).app(cx);
    let hwnd = passkey_flow::hwnd_of(window);
    let st = state.clone();
    crate::ui::modals::account::open_mfa_flow(window, cx, &state, move |ticket, window, cx| {
        let Some(ticket) = ticket else { return };
        let Some(api) = st.read(cx).api.clone() else {
            return;
        };
        let fut = passkey_flow::add_passkey(api, app, hwnd, ticket, passkey_flow::device_name());
        window
            .spawn(cx, async move |cx| {
                let r = crate::runtime::run(fut).await;
                let _ = cx.update(|window, cx| match r {
                    Ok(Ok(_)) => {
                        snackbar(t("Passkey added.").into_owned(), cx);
                        refresh(&page, cx);
                    }
                    Ok(Err(e)) if e.is_cancelled() => {}
                    Ok(Err(passkey_flow::PasskeyError::Device(
                        crate::platform::passkey::Failure::Exists,
                    ))) => {
                        snackbar(
                            t("This device already has a passkey for your account.").into_owned(),
                            cx,
                        );
                    }
                    Ok(Err(e)) => show_error(e.text(), window, cx),
                    Err(e) => show_error(e.to_string(), window, cx),
                });
            })
            .detach();
    });
}

/// `remove`: a ticket, then `DELETE /auth/passkey/:id`.
fn remove(page: WeakEntity<Passkeys>, id: String, window: &mut Window, cx: &mut gpui::App) {
    let Some(entity) = page.upgrade() else { return };
    let state = entity.read(cx).state.clone();
    let st = state.clone();
    crate::ui::modals::account::open_mfa_flow(window, cx, &state, move |ticket, window, cx| {
        let Some(ticket) = ticket else { return };
        let Some(api) = st.read(cx).api.clone() else {
            return;
        };
        window
            .spawn(cx, async move |cx| {
                let r = crate::runtime::run(async move { api.remove_passkey(&id, &ticket).await })
                    .await;
                let _ = cx.update(|window, cx| match r {
                    Ok(Ok(())) => refresh(&page, cx),
                    Ok(Err(e)) => show_error(crate::errors::error_text(&e), window, cx),
                    Err(e) => show_error(e.to_string(), window, cx),
                });
            })
            .detach();
    });
}

/// "Added {date}" (`toLocaleDateString()`)
fn added(created_at: &str) -> String {
    let date = chrono::DateTime::parse_from_rfc3339(created_at)
        .map(|d| {
            crate::ui::time::timestamp(d.timestamp(), zrzur_markdown::TimestampStyle::ShortDate)
                .trim()
                .to_owned()
        })
        .unwrap_or_default();
    crate::ui::tf("Added {0}", &[crate::ui::arg(date)])
}

/// The rows for the Security section (none where passkeys do not work).
/// `mfa_loading`: the MFA status is not read yet (the web's `mfa.isLoading`).
pub fn rows(
    entity: &Entity<Passkeys>,
    p: &crate::theme::Palette,
    mfa_loading: bool,
    cx: &gpui::App,
) -> Vec<Row> {
    let this = entity.read(cx);
    if !this.supported(cx) {
        return Vec::new();
    }
    let page = entity.downgrade();
    let full = this.list.as_ref().is_some_and(|l| l.len() >= PASSKEY_LIMIT);
    let disabled = mfa_loading || this.list.is_none() || full;
    let add_page = page.clone();
    let mut rows = vec![
        row("acc-passkeys", t("Passkeys"))
            .icon(L::ShieldCheck)
            .description(t(
                "Sign in with your device's fingerprint, face or PIN instead of your password.",
            ))
            .control(
                row_button(p, "acc-passkey-add", t("Add"), Variant::Tonal)
                    .when(disabled, |d| d.opacity(0.5))
                    .when(!disabled, |d| {
                        d.on_click(move |_, window, cx| add(add_page.clone(), window, cx))
                    }),
            ),
    ];
    for (i, passkey) in this.list.iter().flatten().enumerate() {
        let (page, id) = (page.clone(), passkey.id.clone());
        rows.push(
            row(("acc-passkey", i), crate::ui::dir_text::line(&passkey.name))
                .icon(L::Key)
                .description(added(&passkey.created_at))
                .control(
                    row_button(p, ("acc-passkey-remove", i), t("Remove"), Variant::Outlined)
                        .on_click(move |_, window, cx| {
                            remove(page.clone(), id.clone(), window, cx)
                        }),
                ),
        );
    }
    rows
}

/// A new list for the Account page; the page redraws when it changes.
pub fn create<V: 'static>(state: &Entity<AppState>, cx: &mut Context<V>) -> Entity<Passkeys> {
    let entity = cx.new(|cx| Passkeys::new(state.clone(), cx));
    cx.observe(&entity, |_, _, cx| cx.notify()).detach();
    entity
}

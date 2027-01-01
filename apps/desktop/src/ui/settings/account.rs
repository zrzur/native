//! My account → Account, ported from the web's `settings/user/Account.tsx`
//! (`MyAccount`, `EditAccount`, `Security`, `ManageAccount`),
//! `user/account/UserSummary.tsx`, `user/account/AgeSettings.tsx` and
//! `user/StreamerMode.tsx`. The web's dialogs (edit username, email,
//! password) are [`FormDialog`].

use gpui::{
    AppContext, Context, Entity, FontWeight, IntoElement, ParentElement, Render, SharedString,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px,
};
use gpui_component::{
    Icon, WindowExt as _,
    button::{Button, ButtonVariants as _},
    input::InputState,
    v_flex,
};
use gpui_kit_assets::IconName as L;
use zrzur_core::models as v0;
use zrzur_i18n::t;

use super::parts::{self, Variant, hrow, row, row_button, section, text};
use crate::state::{AppState, SettingsTarget};
use crate::ui::avatar::{avatar_on, presence_of, user_avatar};
use crate::ui::modals::{error_line, footer};
use crate::ui::{api_call, colors, is_rtl, time};

pub struct AccountPage {
    state: Entity<AppState>,
    email: Option<String>,
    birth: Option<String>,
    mfa: Option<v0::MultiFactorStatus>,
    owns_servers: bool,
    /// (lane passkey) the `Passkeys` rows of Security
    passkeys: Entity<super::passkeys::Passkeys>,
    /// (lane gaps) `deletionInfo`: the days between confirming a deletion
    /// and the erasure, and the contact address (from the data export info)
    deletion: Option<(Option<i64>, String)>,
}

impl AccountPage {
    pub fn new(state: Entity<AppState>, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        let me = state
            .read(cx)
            .store
            .me()
            .map(|u| u.id.clone())
            .unwrap_or_default();
        let owns_servers = state.read(cx).store.servers.values().any(|s| s.owner == me);
        api_call(
            &state,
            cx,
            |api| async move { api.account().await },
            |this: &mut Self, r, cx| {
                if let Ok(v) = r {
                    this.birth = v
                        .pointer("/age/birth_month")
                        .or(v.get("birth_month"))
                        .and_then(|e| e.as_str())
                        .map(str::to_owned);
                }
                cx.notify();
            },
        );
        api_call(
            &state,
            cx,
            |api| async move { api.mfa_status().await },
            |this: &mut Self, r, cx| {
                this.mfa = r.ok();
                cx.notify();
            },
        );
        // (lane gaps) the number of days and the contact address come from
        // the server, so each exists once (`fetchDataExport`)
        api_call(
            &state,
            cx,
            |api| async move { api.data_export_info().await },
            |this: &mut Self, r, cx| {
                if let Ok(v) = r {
                    let days = v.get("deletion_grace_days").and_then(|d| d.as_i64());
                    let contact = v
                        .get("contact_email")
                        .and_then(|c| c.as_str())
                        .unwrap_or("privacy@zrzur.com")
                        .to_owned();
                    this.deletion = Some((days, contact));
                }
                cx.notify();
            },
        );
        let passkeys = super::passkeys::create(&state, cx);
        Self {
            state,
            email: None,
            birth: None,
            mfa: None,
            owns_servers,
            passkeys,
            deletion: None,
        }
    }

    /// Reads the MFA status again (after a change in Security).
    fn refresh_mfa(&mut self, cx: &mut Context<Self>) {
        api_call(
            &self.state,
            cx,
            |api| async move { api.mfa_status().await },
            |this: &mut Self, r, cx| {
                this.mfa = r.ok();
                cx.notify();
            },
        );
    }

    fn reveal(&mut self, cx: &mut Context<Self>) {
        api_call(
            &self.state,
            cx,
            |api| async move { api.account().await },
            |this: &mut Self, r, cx| {
                if let Ok(v) = r {
                    this.email = v.get("email").and_then(|e| e.as_str()).map(str::to_owned);
                }
                cx.notify();
            },
        );
    }
}

/// The web's `mfaFlow(..)` then a ticketed call: `done` gets its result in
/// the window; `cancelled` runs when no ticket came back.
fn with_ticket<T, Fut>(
    state: &Entity<AppState>,
    window: &mut Window,
    cx: &mut gpui::App,
    call: impl FnOnce(zrzur_core::Api, String) -> Fut + 'static,
    done: impl FnOnce(Result<T, String>, &mut Window, &mut gpui::App) + 'static,
    cancelled: impl FnOnce(&mut Window, &mut gpui::App) + 'static,
) where
    T: Send + 'static,
    Fut: std::future::Future<Output = Result<T, zrzur_core::ApiError>> + Send + 'static,
{
    let st = state.clone();
    crate::ui::modals::account::open_mfa_flow(window, cx, state, move |ticket, window, cx| {
        let Some(ticket) = ticket else {
            cancelled(window, cx);
            return;
        };
        let Some(api) = st.read(cx).api.clone() else {
            return;
        };
        let fut = call(api, ticket);
        window
            .spawn(cx, async move |cx| {
                let r = match crate::runtime::run(fut).await {
                    Ok(Ok(v)) => Ok(v),
                    Ok(Err(e)) => Err(crate::errors::error_text(&e)),
                    Err(e) => Err(e.to_string()),
                };
                let _ = cx.update(|window, cx| done(r, window, cx));
            })
            .detach();
    });
}

/// (lane gaps) `disableAccount` / `deleteAccount`: a ticket (the web's
/// `mfaFlow`), the call, then `logout()`. Closing or cancelling the
/// confirmation leaves the account untouched.
fn manage_account(state: &Entity<AppState>, delete: bool, window: &mut Window, cx: &mut gpui::App) {
    let st = state.clone();
    with_ticket(
        state,
        window,
        cx,
        move |api, ticket| async move {
            if delete {
                api.delete_account(&ticket).await
            } else {
                api.disable_account(&ticket).await
            }
        },
        move |r, window, cx| match r {
            Ok(()) => st.update(cx, |s, cx| s.sign_out(cx)),
            Err(e) => show_error(e, window, cx),
        },
        |_, _| {},
    );
}

/// `showError`.
fn show_error(e: String, window: &mut Window, cx: &mut gpui::App) {
    crate::ui::modals::misc::open_error2(window, cx, None, e);
}

fn refresh(page: &gpui::WeakEntity<AccountPage>, cx: &mut gpui::App) {
    let _ = page.update(cx, |this, cx| this.refresh_mfa(cx));
}

/// "Two-factor setup cancelled." (the web's snackbar)
fn setup_cancelled(cx: &mut gpui::App) {
    crate::ui::kit::snackbar::Snackbars::show(
        crate::ui::kit::snackbar::SnackbarItem::new(t("Two-factor setup cancelled.").into_owned()),
        cx,
    );
}

/// `generateRecoveryCodes`: a ticket, new codes, then `mfa_recovery`.
fn generate_recovery_codes(
    state: &Entity<AppState>,
    page: gpui::WeakEntity<AccountPage>,
    window: &mut Window,
    cx: &mut gpui::App,
) {
    let st = state.clone();
    with_ticket(
        state,
        window,
        cx,
        |api, ticket| async move { api.generate_recovery_codes(&ticket).await },
        move |r, window, cx| {
            match r {
                Ok(codes) => {
                    crate::ui::modals::account::open_mfa_recovery(window, cx, &st, codes);
                }
                Err(e) => show_error(e, window, cx),
            }
            refresh(&page, cx);
        },
        |_, _| {},
    );
}

/// `setupAuthenticatorApp`: a ticket, a new secret, then `mfa_enable_totp`.
fn setup_authenticator(
    state: &Entity<AppState>,
    page: gpui::WeakEntity<AccountPage>,
    window: &mut Window,
    cx: &mut gpui::App,
) {
    let st = state.clone();
    with_ticket(
        state,
        window,
        cx,
        |api, ticket| async move { api.totp_generate_secret(&ticket).await },
        move |r, window, cx| match r {
            Ok(secret) => {
                let who = st
                    .read(cx)
                    .store
                    .me()
                    .map(|u| u.username.clone())
                    .unwrap_or_default();
                crate::ui::modals::account::open_mfa_enable_totp(
                    window,
                    cx,
                    &st,
                    who,
                    secret.secret,
                    move |on, _, cx| {
                        if !on {
                            setup_cancelled(cx);
                        }
                        refresh(&page, cx);
                    },
                );
            }
            Err(e) => show_error(e, window, cx),
        },
        |_, cx| setup_cancelled(cx),
    );
}

/// `disableAuthenticatorApp`.
fn disable_authenticator(
    state: &Entity<AppState>,
    page: gpui::WeakEntity<AccountPage>,
    window: &mut Window,
    cx: &mut gpui::App,
) {
    with_ticket(
        state,
        window,
        cx,
        |api, ticket| async move { api.totp_disable(&ticket).await },
        move |r, window, cx| {
            if let Err(e) = r {
                show_error(e, window, cx);
            }
            refresh(&page, cx);
        },
        |_, _| {},
    );
}

/// "April 1995" from "1995-04".
fn month_year(s: &str) -> String {
    // (lane setx) `{ month: "long", year: "numeric" }` in the app's language
    use chrono::Datelike;
    chrono::NaiveDate::parse_from_str(&format!("{s}-01"), "%Y-%m-%d")
        .map(|d| crate::ui::time::month_title(d.year(), d.month()))
        .unwrap_or_else(|_| s.to_owned())
}

impl Render for AccountPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let s = self.state.read(cx);
        let me = s.store.me().cloned();
        let username = me.as_ref().map(|u| u.username.clone()).unwrap_or_default();
        let state = self.state.clone();

        // ---- UserSummary
        let summary = user_summary(&p, &self.state, true, cx);

        // ---- EditAccount
        let st = state.clone();
        let st2 = state.clone();
        let st3 = state.clone();
        // streamer mode where windows cannot be hidden: covered
        let covered = crate::ui::stream_privacy::masked();
        let email = self
            .email
            .clone()
            .filter(|_| !covered)
            .unwrap_or_else(|| "•••••••••••@•••••••••••".into());
        let mut email_controls = hrow().gap(px(4.));
        if self.email.is_none() && !covered {
            email_controls = email_controls.child(
                parts::icon_button(&p, "acc-reveal", L::Eye, t("Reveal"), Variant::Text)
                    .on_click(cx.listener(|this, _, _, cx| this.reveal(cx))),
            );
        }
        email_controls = email_controls.child(
            row_button(&p, "acc-email", t("Change"), Variant::Tonal).on_click(
                move |_, window, cx| {
                    crate::ui::modals::account::open_edit_email(window, cx, &st2);
                },
            ),
        );
        let birth_desc = self
            .birth
            .as_ref()
            .map(|b| format!("{} · {}", month_year(b), t("Stated by you, not verified.")))
            .unwrap_or_else(|| t("Not set up").into_owned());
        let info = section(t("Account information"))
            .row(
                row("acc-username", t("Username"))
                    .icon(L::AtSign)
                    .description(username.clone())
                    .control(
                        row_button(&p, "acc-username-edit", t("Edit"), Variant::Tonal).on_click(
                            move |_, window, cx| {
                                crate::ui::modals::account::open_edit_username(window, cx, &st);
                            },
                        ),
                    ),
            )
            .row(
                row("acc-email-row", t("Email"))
                    .icon(L::Mail)
                    .description(email)
                    .control(email_controls),
            )
            .row(
                row("acc-password", t("Password"))
                    .icon(L::RectangleEllipsis)
                    .control(
                        row_button(&p, "acc-password-change", t("Change"), Variant::Tonal)
                            .on_click(move |_, window, cx| {
                                crate::ui::modals::account::open_edit_password(window, cx, &st3);
                            }),
                    ),
            )
            .row(
                row("acc-birth", t("Month and year of birth"))
                    .icon(L::Cake)
                    .description(birth_desc)
                    .control({
                        // lane setx: `AgeSettings` editing (birth_month.rs)
                        let (st4, current, me) = (
                            self.state.clone(),
                            self.birth.clone(),
                            cx.entity().downgrade(),
                        );
                        row_button(&p, "acc-birth-change", t("Change"), Variant::Tonal).on_click(
                            move |_, window, cx| {
                                let me = me.clone();
                                let changed: std::rc::Rc<dyn Fn(Option<String>, &mut gpui::App)> =
                                    std::rc::Rc::new(move |v, cx| {
                                        let _ = me.update(cx, |this: &mut AccountPage, cx| {
                                            this.birth = v;
                                            cx.notify();
                                        });
                                    });
                                super::birth_month::open_age_dialog(
                                    &st4,
                                    current.clone(),
                                    changed,
                                    window,
                                    cx,
                                );
                            },
                        )
                    }),
            );

        // ---- Security
        let status = |on: Option<bool>| match on {
            None => parts::status(&p, t("Checking…"), None).into_any_element(),
            Some(true) => parts::status(&p, t("Enabled"), Some(p.success)).into_any_element(),
            Some(false) => parts::status(&p, t("Not set up"), None).into_any_element(),
        };
        let totp = self.mfa.as_ref().map(|m| m.totp_mfa);
        let recovery = self.mfa.as_ref().map(|m| m.recovery_active);
        let loading = self.mfa.is_none();
        let page = cx.entity().downgrade();
        let (pg1, pg2, pg3) = (page.clone(), page.clone(), page);
        let (sa, sb, sc) = (state.clone(), state.clone(), state.clone());
        let security = section(t("Security"))
            .row(
                row("acc-totp", t("Authenticator app"))
                    .icon(L::Smartphone)
                    .title_extra(status(totp))
                    .control(if totp == Some(true) {
                        row_button(&p, "acc-totp-remove", t("Remove"), Variant::Outlined).on_click(
                            move |_, window, cx| {
                                disable_authenticator(&sa, pg1.clone(), window, cx)
                            },
                        )
                    } else {
                        row_button(&p, "acc-totp-setup", t("Set up"), Variant::Filled)
                            .when(loading, |d| d.opacity(0.5))
                            .when(!loading, |d| {
                                d.on_click(move |_, window, cx| {
                                    setup_authenticator(&sb, pg2.clone(), window, cx)
                                })
                            })
                    }),
            )
            .row(
                row("acc-recovery", t("Recovery codes"))
                    .icon(L::Key)
                    .title_extra(status(recovery))
                    .description(t(
                        "One-time backup codes for when you can't use your authenticator.",
                    ))
                    .control(
                        row_button(&p, "acc-recovery-gen", t("Generate"), Variant::Tonal)
                            .when(loading, |d| d.opacity(0.5))
                            .when(!loading, |d| {
                                d.on_click(move |_, window, cx| {
                                    generate_recovery_codes(&sc, pg3.clone(), window, cx)
                                })
                            })
                            .when(recovery == Some(true), |d| {
                                d.tooltip(|window, cx| {
                                    crate::ui::kit::tooltip::tooltip(
                                        t("Replaces your current codes").into_owned(),
                                    )(window, cx)
                                })
                            }),
                    ),
            )
            // (lane passkey) `<Passkeys />`
            .rows(super::passkeys::rows(&self.passkeys, &p, loading, cx));

        // ---- ManageAccount (danger zone)
        let delete_desc = if self.owns_servers {
            t("You own servers. Delete them or give them to someone else first, then you can delete your account.").into_owned()
        } else {
            let contact = self
                .deletion
                .as_ref()
                .map(|(_, c)| c.clone())
                .unwrap_or_else(|| "privacy@zrzur.com".into());
            match self
                .deletion
                .as_ref()
                .and_then(|(days, _)| *days)
                .filter(|d| *d > 0)
            {
                Some(days) => crate::ui::tf(
                    "Your account and your data (including your messages and friends list) will be erased {0} days after you confirm by email. Some records we must keep by law, such as payments, stay for the time the law requires. You can cancel before then: sign in and choose Keep my account, or write to {1}. Download a copy of your data first: after you confirm, signing in only lets you keep your account.",
                    &[crate::ui::arg(days.to_string()), crate::ui::arg(contact)],
                ),
                None => crate::ui::tf(
                    "Your account and your data (including your messages and friends list) will be erased after you confirm by email and a waiting period. Some records we must keep by law, such as payments, stay for the time the law requires. You can cancel before then: sign in and choose Keep my account, or write to {0}. Download a copy of your data first: after you confirm, signing in only lets you keep your account.",
                    &[crate::ui::arg(contact)],
                ),
            }
        };
        let (sd, se) = (state.clone(), state.clone());
        let owns = self.owns_servers;
        let manage = section(t("Account management"))
            .row(
                row("acc-disable", t("Disable account"))
                    .danger(true)
                    .icon(L::Ban)
                    .description(t("You can't sign in until support turns your account back on. Your data is kept."))
                    .control(
                        row_button(&p, "acc-disable-btn", t("Disable"), Variant::Outlined)
                            .when(loading, |d| d.opacity(0.5))
                            .when(!loading, |d| d.on_click(move |_, window, cx| manage_account(&sd, false, window, cx))),
                    ),
            )
            .row(
                row("acc-delete", t("Delete account"))
                    .danger(true)
                    .icon(L::Trash)
                    .description(delete_desc)
                    .control(
                        row_button(&p, "acc-delete-btn", t("Delete"), Variant::Danger)
                            .when(owns || loading, |d| d.opacity(0.5))
                            .when(!owns && !loading, |d| d.on_click(move |_, window, cx| manage_account(&se, true, window, cx))),
                    ),
            );

        // lane setx: `ChangeRequests` under the summary
        let requests = super::account_notices::change_requests(&self.state, window, cx);
        parts::page()
            // one child: with no requests there is no gap for them
            .child(v_flex().w_full().child(summary).child(requests))
            .child(info.render(&p))
            .child(security.render(&p))
            .child(manage.render(&p))
    }
}

/// `UserSummary`: the banner strip (96, the accent-tinted gradient), the
/// avatar (76 in a 4px ring, 50 up into the banner), display name 20/600,
/// username 14 secondary, "Member since" 12 muted with a cake, and the
/// tonal "Edit profile" button (sm). Panel surface, radius 16.
pub fn user_summary<V: 'static>(
    p: &crate::theme::Palette,
    state: &Entity<AppState>,
    edit: bool,
    cx: &mut Context<V>,
) -> impl IntoElement + use<V> {
    let s = state.read(cx);
    let me = s.store.me();
    let name = me
        .map(|u| crate::ui::people::name_in(&s.store, &u.id, None))
        .unwrap_or_default();
    let username = me.map(|u| u.username.clone()).unwrap_or_default();
    let pic = me.and_then(|u| user_avatar(s, &u.id, None));
    let presence = presence_of(p, me);
    let since = me
        .map(|u| {
            time::timestamp(
                time::ulid_ms(&u.id) / 1000,
                zrzur_markdown::TimestampStyle::LongDate,
            )
        })
        .unwrap_or_default();
    let st = state.clone();
    let rtl = is_rtl();
    // the accent, about a quarter, in the dark page
    // (one flat colour, as everywhere: docs/design)
    let banner = gpui::rgb(0x4A1933);
    v_flex()
        .w_full()
        .overflow_hidden()
        .rounded(px(crate::ui::kit::shape::card()))
        .border_1()
        .border_color(parts::card_border())
        .bg(p.card)
        // the banner cut to the card's corner inside its 1 px border (GPUI's
        // clip is square)
        .child(
            div()
                .h(px(96.))
                .w_full()
                .rounded_t(px((crate::ui::kit::shape::card() - 1.).max(0.)))
                .bg(banner),
        )
        .child(
            hrow()
                .w_full()
                .items_start()
                .gap(px(16.))
                .pt(px(12.))
                .px(px(20.))
                .pb(px(16.))
                // a narrow window: the button goes under the name
                .when(edit && crate::ui::screens::phone(), |d| {
                    d.flex_wrap().map(|d| {
                        if rtl {
                            d.justify_start()
                        } else {
                            d.justify_end()
                        }
                    })
                })
                .child(
                    div()
                        .flex_none()
                        .mt(px(-50.))
                        .p(px(4.))
                        .rounded_full()
                        .bg(crate::ui::frame::tok::current().bg_popover)
                        .child(avatar_on(
                            pic,
                            76.,
                            p,
                            Some(presence),
                            crate::ui::avatar::Ring::on(
                                crate::ui::frame::tok::current().bg_popover,
                            ),
                        )),
                )
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .when(edit && crate::ui::screens::phone(), |d| d.min_w(px(160.)))
                        .gap(px(2.))
                        .child(
                            crate::ui::settings::parts::text_one(
                                name.clone(),
                                20.,
                                26.,
                                FontWeight::SEMIBOLD,
                                p.fg_primary,
                            )
                            .truncate()
                            .when(rtl, |d| d.text_right()),
                        )
                        // the same word twice under each other says nothing
                        .when(!username.is_empty() && username != name, |d| {
                            d.child(
                                crate::ui::settings::parts::text_one(
                                    format!("\u{2066}@{username}\u{2069}"),
                                    14.,
                                    21.,
                                    FontWeight::NORMAL,
                                    p.fg_secondary,
                                )
                                .truncate()
                                .when(rtl, |d| d.text_right()),
                            )
                        })
                        .child(
                            hrow()
                                .mt(px(4.))
                                .gap(px(6.))
                                .items_center()
                                .child(
                                    Icon::new(L::Cake)
                                        .size(px(14.))
                                        .text_color(parts::icon_muted()),
                                )
                                .child(text(
                                    zrzur_i18n::t_args(
                                        "Member since {0}",
                                        &[(
                                            "0",
                                            zrzur_i18n::Arg::Str(since.trim().to_owned().into()),
                                        )],
                                    ),
                                    12.,
                                    18.,
                                    FontWeight::NORMAL,
                                    p.fg_muted,
                                )),
                        ),
                )
                .when(edit, |d| {
                    d.child(
                        // the web's `& > button { align-self: center }` misses it
                        // (its parent is the `display: contents` EditSlot), so the
                        // button sits at the top of the row
                        div().child(
                            parts::icon_button(
                                p,
                                "summary-edit-profile",
                                L::Pencil,
                                t("Edit profile"),
                                Variant::Tonal,
                            )
                            .on_click(move |_, _, cx| {
                                st.update(cx, |s, cx| {
                                    s.open_settings(SettingsTarget::User("profile".into()), cx)
                                })
                            }),
                        ),
                    )
                }),
        )
}

// ------------------------------------------------------------- dialogs

#[derive(Clone, Copy, PartialEq)]
pub enum Form {
    Username,
    Email,
    Password,
}

/// The web's `edit_username`, `edit_email` and `edit_password` dialogs:
/// the new value and the current password.
pub struct FormDialog {
    state: Entity<AppState>,
    form: Form,
    value: Entity<InputState>,
    password: Entity<InputState>,
    busy: bool,
    error: Option<String>,
}

impl FormDialog {
    pub fn open(form: Form, state: Entity<AppState>, window: &mut Window, cx: &mut gpui::App) {
        let current_name = state
            .read(cx)
            .store
            .me()
            .map(|u| u.username.clone())
            .unwrap_or_default();
        let view = cx.new(|cx| {
            let value = cx.new(|cx| {
                let s = InputState::new(window, cx);
                match form {
                    Form::Username => s.default_value(current_name),
                    Form::Email => s,
                    Form::Password => s.masked(true),
                }
            });
            let password = cx.new(|cx| InputState::new(window, cx).masked(true));
            FormDialog {
                state,
                form,
                value,
                password,
                busy: false,
                error: None,
            }
        });
        let title = match form {
            Form::Username => t("Change your username"),
            Form::Email => t("Change your email"),
            Form::Password => t("Change your password"),
        };
        crate::ui::modals::show(window, cx, Some(title.into_owned()), 440., view);
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let value = self.value.read(cx).value().trim().to_owned();
        let current = self.password.read(cx).value().to_string();
        if value.is_empty() || current.is_empty() || self.busy {
            self.error = Some(t("Please fill in this field.").into_owned());
            cx.notify();
            return;
        }
        // the server's username rule, before it refuses
        if self.form == Form::Username {
            if let Some(problem) = crate::ui::modals::switcher::username_problem(&value) {
                self.error = Some(problem);
                cx.notify();
                return;
            }
        }
        self.busy = true;
        self.error = None;
        cx.notify();
        let form = self.form;
        crate::ui::modals::call(
            &self.state,
            window,
            cx,
            move |api| async move {
                match form {
                    Form::Username => api.change_username(&value, &current).await.map(Some),
                    Form::Email => {
                        let ticket = api
                            .mfa_ticket(&v0::MFAResponse::Password {
                                password: current.clone(),
                            })
                            .await?;
                        api.change_email(
                            &v0::DataChangeEmail {
                                email: value,
                                current_password: current,
                            },
                            &ticket.token,
                        )
                        .await
                        .map(|_| None)
                    }
                    Form::Password => {
                        let ticket = api
                            .mfa_ticket(&v0::MFAResponse::Password {
                                password: current.clone(),
                            })
                            .await?;
                        api.change_password(
                            &v0::DataChangePassword {
                                password: value,
                                current_password: current,
                            },
                            &ticket.token,
                        )
                        .await
                        .map(|_| None)
                    }
                }
            },
            |this: &mut Self, r, window, cx| {
                this.busy = false;
                match r {
                    Ok(user) => {
                        if let Some(user) = user {
                            this.state.update(cx, |s, cx| {
                                s.store.upsert_user(user);
                                cx.notify();
                            });
                        }
                        window.close_dialog(cx);
                    }
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }
}

impl Render for FormDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let first: SharedString = match self.form {
            Form::Username => t("Username"),
            Form::Email => t("Email"),
            Form::Password => t("New password"),
        }
        .into_owned()
        .into();
        v_flex()
            .gap_3()
            .child(
                crate::ui::kit::TextField::new("account-form-value", &self.value)
                    .label(first)
                    .disabled(self.busy),
            )
            .child(
                crate::ui::kit::TextField::new("account-form-password", &self.password)
                    .label(t("Current password").into_owned())
                    .password()
                    .disabled(self.busy),
            )
            .child(error_line(cx, self.error.as_ref()))
            .child(
                footer()
                    .child(
                        Button::new("cancel")
                            .ghost()
                            .label(t("Cancel").into_owned())
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    )
                    .child(
                        Button::new("save")
                            .primary()
                            .label(t("Save").into_owned())
                            .loading(self.busy)
                            .on_click(cx.listener(|this, _, window, cx| this.submit(window, cx))),
                    ),
            )
    }
}

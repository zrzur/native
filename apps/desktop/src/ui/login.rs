//! Sign-in: the web's `components/auth/src/flows/FlowLogin.tsx` and
//! `FlowMfaStep.tsx` — email and password, then the second step when the
//! account has one (authenticator code or recovery code).

use gpui::{
    AppContext, ClickEvent, Context, Entity, FontWeight, IntoElement, ParentElement, Render, Styled, Subscription,
    Window, div, prelude::FluentBuilder, px,
};
use gpui_component::button::{Button, ButtonVariants as _};
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::{h_flex, v_flex};
use serde_json::json;
use zrzur_core::models as v0;
use zrzur_core::{Api, ApiError};
use zrzur_i18n::t;

use super::colors;
use crate::runtime::run;
use crate::state::AppState;

enum Step {
    Password,
    Mfa { ticket: String, recovery: bool },
}

pub struct LoginView {
    state: Entity<AppState>,
    email: Entity<InputState>,
    password: Entity<InputState>,
    code: Entity<InputState>,
    step: Step,
    busy: bool,
    error: Option<String>,
    _subs: Vec<Subscription>,
}

impl LoginView {
    pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let email = cx.new(|cx| InputState::new(window, cx).placeholder(t("Email").into_owned()));
        let password = cx.new(|cx| InputState::new(window, cx).placeholder(t("Password").into_owned()).masked(true));
        let code = cx.new(|cx| InputState::new(window, cx).placeholder(t("Code from your authenticator app").into_owned()));
        let enter = |this: &mut Self, _: &Entity<InputState>, ev: &InputEvent, window: &mut Window, cx: &mut Context<Self>| {
            if let InputEvent::PressEnter { .. } = ev {
                this.submit(window, cx);
            }
        };
        let subs = vec![
            cx.subscribe_in(&email, window, enter),
            cx.subscribe_in(&password, window, enter),
            cx.subscribe_in(&code, window, enter),
        ];
        email.update(cx, |s, cx| s.focus(window, cx));
        Self { state, email, password, code, step: Step::Password, busy: false, error: None, _subs: subs }
    }

    fn on_submit(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.submit(window, cx);
    }

    fn submit(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let base = self.state.read(cx).api_base.clone();
        let friendly = format!("Zrzur Desktop on {}", host_name());
        let body = match &self.step {
            Step::Password => {
                let email = self.email.read(cx).value().trim().to_owned();
                let password = self.password.read(cx).value().to_string();
                if email.is_empty() || password.is_empty() {
                    self.error = Some(t("Please fill in this field.").into_owned());
                    cx.notify();
                    return;
                }
                json!({ "email": email, "password": password, "friendly_name": friendly })
            }
            Step::Mfa { ticket, recovery } => {
                let code = self.code.read(cx).value().trim().replace(' ', "");
                if code.is_empty() {
                    self.error = Some(t("Please fill in this field.").into_owned());
                    cx.notify();
                    return;
                }
                let response = if *recovery { json!({ "recovery_code": code }) } else { json!({ "totp_code": code }) };
                json!({ "mfa_ticket": ticket, "mfa_response": response, "friendly_name": friendly })
            }
        };
        let Ok(data) = serde_json::from_value::<v0::DataLogin>(body) else { return };
        self.busy = true;
        self.error = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = run(async move { Api::new(&base).login(&data).await }).await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                match result {
                    Ok(Ok(v0::ResponseLogin::Success(session))) => {
                        this.state.update(cx, |s, cx| s.signed_in(session, cx));
                    }
                    Ok(Ok(v0::ResponseLogin::MFA { ticket, allowed_methods })) => {
                        let totp = allowed_methods.iter().any(|m| matches!(m, v0::MFAMethod::Totp));
                        this.step = Step::Mfa { ticket, recovery: !totp };
                    }
                    Ok(Ok(v0::ResponseLogin::Disabled { .. })) => {
                        this.error = Some(t("Something went wrong").into_owned());
                    }
                    Ok(Err(e)) => this.error = Some(login_error(&e)),
                    Err(e) => this.error = Some(e.to_string()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn toggle_recovery(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        if let Step::Mfa { recovery, .. } = &mut self.step {
            *recovery = !*recovery;
            let key = if *recovery { "Recovery code" } else { "Code from your authenticator app" };
            self.code.update(cx, |s, cx| {
                s.set_placeholder(t(key).into_owned(), window, cx);
                s.set_value("", window, cx);
            });
        }
        cx.notify();
    }

    fn back(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.step = Step::Password;
        self.error = None;
        cx.notify();
    }
}

fn login_error(e: &ApiError) -> String {
    crate::errors::error_text(e)
}

fn host_name() -> String {
    std::env::var("COMPUTERNAME").or_else(|_| std::env::var("HOSTNAME")).unwrap_or_else(|_| "this computer".into())
}

impl Render for LoginView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let card = v_flex()
            .w(px(440.))
            .p(px(32.))
            .gap_4()
            .bg(p.boxed)
            .border_1()
            .border_color(p.float_border)
            .rounded(px(16.))
            .shadow_lg();

        let card = match &self.step {
            Step::Password => card
                .child(
                    v_flex()
                        .items_center()
                        .gap_1()
                        .child(div().text_2xl().font_weight(FontWeight::BOLD).text_color(p.header_primary).child(t("Welcome back").into_owned()))
                        .child(div().text_sm().text_color(p.fg_secondary).child(t("Log in to pick up right where you left off.").into_owned())),
                )
                .child(field(&p, t("Email").into_owned(), Input::new(&self.email)))
                .child(field(&p, t("Password").into_owned(), Input::new(&self.password).mask_toggle())),
            Step::Mfa { recovery, .. } => card
                .child(
                    v_flex()
                        .items_center()
                        .gap_1()
                        .child(div().text_xl().font_weight(FontWeight::BOLD).text_color(p.header_primary).child(t("Confirm it's you").into_owned()))
                        .child(div().text_sm().text_color(p.fg_secondary).child(
                            if *recovery {
                                t("Enter one of the recovery codes you saved.")
                            } else {
                                t("Enter the 6-digit code from your authenticator app.")
                            }
                            .into_owned(),
                        )),
                )
                .child(Input::new(&self.code))
                .child(
                    h_flex()
                        .justify_between()
                        .child(Button::new("back").ghost().label(t("Go back").into_owned()).on_click(cx.listener(Self::back)))
                        .child(
                            Button::new("recovery")
                                .ghost()
                                .label(
                                    if *recovery { t("Use your authenticator app") } else { t("Use a recovery code instead") }.into_owned(),
                                )
                                .on_click(cx.listener(Self::toggle_recovery)),
                        ),
                ),
        };

        let card = card
            .when_some(self.error.clone(), |c, e| c.child(div().text_sm().text_color(p.error).child(e)))
            .child(
                Button::new("login")
                    .primary()
                    .w_full()
                    .label(if self.busy { t("Logging you in…") } else { t("Log in") }.into_owned())
                    .loading(self.busy)
                    .on_click(cx.listener(Self::on_submit)),
            );

        v_flex()
            .size_full()
            .items_center()
            .justify_center()
            .bg(p.bg_app)
            .child(card)
            .child(div().mt_4().text_xs().text_color(p.fg_muted).child(self.state.read(cx).api_base.clone()))
    }
}

fn field(p: &crate::theme::Palette, label: String, input: impl IntoElement) -> impl IntoElement {
    v_flex()
        .gap_1p5()
        .child(div().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(p.fg_secondary).child(label.to_uppercase()))
        .child(input)
}

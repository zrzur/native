//! The flows of `components/auth/src/flows/*` other than the login form:
//! what each one asks the server and what its card shows. Sizes, colours
//! and texts are the web's (`Flow.tsx`, `Form.tsx`, `SignUpConsent.tsx`,
//! `FlowRestricted.tsx`).

use gpui::{
    AnyElement, ClickEvent, Context, Div, Entity, FontWeight, Hsla, IntoElement, ParentElement,
    Styled, Window, div, prelude::*, px,
};
use gpui_component::input::InputState;
use gpui_component::v_flex;
use serde_json::{Value, json};
use zrzur_core::{Api, ApiError};
use zrzur_i18n::t;

use super::super::{Field, LoginView, hairline, picture, row, text};
use super::{
    Change, Deleted, Flow, Restriction, Revert, Route, Verify, error_kind, mail_provider,
    password_strength,
};
use crate::runtime::run;
use crate::theme::Palette;
use crate::ui::{arg, tf};

const SUPPORT: &str = "support@zrzur.com";
pub const GUIDELINES: &str = "https://zrzur.com/legal/community-guidelines";
pub const TERMS: &str = "https://zrzur.com/legal/terms";
pub const PRIVACY: &str = "https://zrzur.com/legal/privacy";

/// The flows' requests, typed in the core (lane core, step 9).
pub(in crate::ui) use zrzur_core::routes_core::AuthRequest;

/// One request to the instance, without a session (the token in the path
/// or the body is the proof).
async fn call(base: String, request: AuthRequest) -> Result<Value, ApiError> {
    Api::new(&base).auth_request(&request).await
}

fn error_text(e: &ApiError) -> String {
    crate::errors::error_text(e)
}

/// Percent-encodes text for a `mailto:` subject.
fn encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// `toLocaleString(locale, { dateStyle: "full", timeStyle: "short" })`,
/// with the month and day names of the app's language.
fn full_date(d: chrono::DateTime<chrono::FixedOffset>) -> String {
    use zrzur_i18n::Locale as L;
    let (locale, pattern) = match zrzur_i18n::locale() {
        L::Ar => (chrono::Locale::ar_SA, "%A، %-d %B %Y %H:%M"),
        L::De => (chrono::Locale::de_DE, "%A, %-d. %B %Y um %H:%M"),
        L::Fr => (chrono::Locale::fr_FR, "%A %-d %B %Y à %H:%M"),
        L::Es => (chrono::Locale::es_ES, "%A, %-d de %B de %Y, %H:%M"),
        L::Ru => (chrono::Locale::ru_RU, "%A, %-d %B %Y г., %H:%M"),
        L::ZhHans => (chrono::Locale::zh_CN, "%Y年%-m月%-d日%A %H:%M"),
        _ => (chrono::Locale::en_GB, "%A %-d %B %Y at %H:%M"),
    };
    crate::ui::dir_text::line(crate::ui::time::intl_tidy(
        d.with_timezone(&chrono::Local)
            .format_localized(pattern, locale)
            .to_string(),
    ))
    .to_string()
}

/// A text with the support address filled in.
fn support(key: &str, address: &str) -> String {
    zrzur_i18n::t_args(key, &[("SUPPORT", arg(address))])
}

/// Where the people who run a server are reached: as shown, and its link.
struct Contact {
    shown: String,
    link: String,
}

/// `dir="auto"`: text from the server reads in the direction of its first
/// letter.
fn auto_rtl(s: &str) -> bool {
    s.chars()
        .find(|c| c.is_alphabetic())
        .is_some_and(|c| matches!(c, '\u{0590}'..='\u{08FF}' | '\u{FB1D}'..='\u{FEFF}'))
}

/// A Lingui rich text (`I accept the <0>Terms</0> …`) as words that wrap,
/// the marked parts as links to `links[n]`.
fn rich(
    s: &str,
    size: f32,
    line: f32,
    color: Hsla,
    link: Hsla,
    links: Vec<String>,
    rtl: bool,
) -> Div {
    let handlers: Vec<Handler> = links
        .into_iter()
        .map(|url| -> Handler {
            std::rc::Rc::new(move |_: &ClickEvent, _: &mut Window, cx: &mut gpui::App| {
                cx.open_url(&url)
            })
        })
        .collect();
    rich_with(s, size, line, color, link, handlers, rtl)
}

/// A click on a link of a rich text.
type Handler = std::rc::Rc<dyn Fn(&ClickEvent, &mut Window, &mut gpui::App)>;

/// A rich text whose `<0>` part runs `on_click` (a link inside the app).
pub(in crate::ui) fn rich_text(
    s: &str,
    size: f32,
    line: f32,
    color: Hsla,
    link: Hsla,
    rtl: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> Div {
    rich_with(
        s,
        size,
        line,
        color,
        link,
        vec![std::rc::Rc::new(on_click)],
        rtl,
    )
}

fn rich_with(
    s: &str,
    size: f32,
    line: f32,
    color: Hsla,
    link: Hsla,
    links: Vec<Handler>,
    rtl: bool,
) -> Div {
    // split into (text, link index) runs
    let mut runs: Vec<(String, Option<usize>)> = Vec::new();
    let mut rest = s;
    while let Some(open) = rest.find('<') {
        let tag_end = rest[open..].find('>').map(|i| open + i);
        let index = tag_end.and_then(|e| rest[open + 1..e].parse::<usize>().ok());
        match (tag_end, index) {
            (Some(e), Some(n)) => {
                let close = format!("</{n}>");
                if let Some(c) = rest[e + 1..].find(&close) {
                    runs.push((rest[..open].to_owned(), None));
                    runs.push((rest[e + 1..e + 1 + c].to_owned(), Some(n)));
                    rest = &rest[e + 1 + c + close.len()..];
                    continue;
                }
                runs.push((rest[..=e].to_owned(), None));
                rest = &rest[e + 1..];
            }
            _ => {
                runs.push((rest[..=open].to_owned(), None));
                rest = &rest[open + 1..];
            }
        }
    }
    runs.push((rest.to_owned(), None));

    let mut words: Vec<AnyElement> = Vec::new();
    let mut key = 0usize;
    for (run, index) in runs {
        // a word keeps the space after it, so the line breaks where a browser would
        let mut pieces: Vec<String> = run.split_inclusive(' ').map(str::to_owned).collect();
        if pieces.is_empty() {
            continue;
        }
        if rtl {
            // a space ending a word belongs on its left in Arabic
            pieces = pieces
                .into_iter()
                .map(|w| w.trim_end().to_owned() + if w.ends_with(' ') { " " } else { "" })
                .collect();
        }
        for piece in pieces {
            if piece.is_empty() {
                continue;
            }
            key += 1;
            let shown = super::super::directed(&piece);
            match index.and_then(|n| links.get(n).cloned()) {
                Some(handler) => words.push(
                    div()
                        .id(("auth-rich", key))
                        .whitespace_nowrap()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(link)
                        .cursor_pointer()
                        .hover(|s| s.underline())
                        .child(shown)
                        .on_click(move |ev, window, cx| handler(ev, window, cx))
                        .into_any_element(),
                ),
                None => words.push(div().whitespace_nowrap().child(shown).into_any_element()),
            }
        }
    }
    row(rtl)
        .flex_wrap()
        .items_baseline()
        .text_size(px(size))
        .line_height(px(line))
        .text_color(color)
        .children(words)
}

impl LoginView {
    /// Opens a page of the flows (the web's `navigate`): a fresh form, and
    /// the request a page makes when it opens.
    pub(in crate::ui) fn navigate(
        &mut self,
        route: Route,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // a QR sign-in panel that was open stops claiming (security review
        // 2026-12-22): a new generation ends its loop
        self.qr = None;
        self.qr_generation += 1;
        self.error = None;
        self.problems.clear();
        self.busy = false;
        self.consent = false;
        self.step = super::super::Step::Password;
        for input in [
            &self.email,
            &self.password,
            &self.new_password,
            &self.code,
            &self.invite,
        ] {
            input.update(cx, |s, cx| s.set_value("", window, cx));
        }
        self.flow = match route {
            Route::Login => Flow::Login,
            Route::Create { code } => {
                let value = code.clone().unwrap_or_default();
                self.invite
                    .update(cx, |s, cx| s.set_value(value, window, cx));
                Flow::Create { code }
            }
            Route::Reset => Flow::Reset,
            Route::ConfirmReset { token } => Flow::ConfirmReset { token },
            Route::Resend => Flow::Resend,
            Route::Check { email, reset } => Flow::Check { email, reset },
            Route::Verify { token } => {
                self.start_verify(token.clone(), window, cx);
                Flow::Verify {
                    token,
                    state: Verify::Verifying,
                }
            }
            Route::ConfirmChange { token } => {
                self.request(
                    AuthRequest::ChangeRequestInfo {
                        token: token.clone(),
                    },
                    window,
                    cx,
                    |this, result, _, _| {
                        if let Flow::ConfirmChange { state, .. } = &mut this.flow {
                            *state = match result {
                                Ok(v)
                                    if v.get("status").and_then(Value::as_str)
                                        == Some("Pending") =>
                                {
                                    Change::Open {
                                        two_factor: v.get("kind").and_then(Value::as_str)
                                            == Some("two_factor"),
                                        new_email: v
                                            .get("new_email")
                                            .and_then(Value::as_str)
                                            .map(str::to_owned),
                                        reason: v
                                            .get("reason")
                                            .and_then(Value::as_str)
                                            .unwrap_or_default()
                                            .to_owned(),
                                        failed: false,
                                    }
                                }
                                _ => Change::Invalid,
                            };
                        }
                    },
                );
                Flow::ConfirmChange {
                    token,
                    state: Change::Loading,
                }
            }
            Route::RevertEmail { id, token } => Flow::RevertEmail {
                id,
                token,
                state: Revert::Ask,
            },
            Route::Invite { code } => {
                // `open_invite` sets the flow and asks the server
                self.open_invite(code, window, cx);
                cx.notify();
                return;
            }
            Route::Delete { token } => {
                self.request(
                    AuthRequest::ConfirmDelete { token },
                    window,
                    cx,
                    |this, result, _, _| {
                        if let Flow::Delete { state } = &mut this.flow {
                            *state = if result.is_ok() {
                                Deleted::Done
                            } else {
                                Deleted::Error
                            };
                        }
                    },
                );
                Flow::Delete {
                    state: Deleted::Waiting,
                }
            }
        };
        cx.notify();
    }

    /// Sends one request and hands the answer to `done` (on the page, with
    /// the window, after `busy` is cleared).
    pub(in crate::ui) fn request(
        &mut self,
        request: AuthRequest,
        window: &mut Window,
        cx: &mut Context<Self>,
        done: impl FnOnce(&mut Self, Result<Value, ApiError>, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let base = self.state.read(cx).api_base.clone();
        let login = matches!(request, AuthRequest::Login(_));
        cx.spawn_in(window, async move |this, cx| {
            let result = match run(call(base.clone(), request)).await {
                Ok(r) => r,
                Err(e) => Err(ApiError::Network(e.to_string())),
            };
            let left = this.update_in(cx, |this, window, cx| {
                // another server was chosen meanwhile: this answer (a session
                // of the one before, above all) is not for it
                if this.state.read(cx).api_base != base {
                    return result.ok();
                }
                this.busy = false;
                done(this, result, window, cx);
                cx.notify();
                None
            });
            // a session no one will use signs itself out
            if login
                && let Ok(Some(value)) = left
                && let Some(token) = super::super::login_qr::unused_session_token(value)
            {
                let _ = run(async move { Api::new(&base).with_token(Some(&token)).logout().await })
                    .await;
            }
        })
        .detach();
    }

    /// The support of the server in use: Zrzur's address, or the contact
    /// page another server names.
    fn contact(&self, cx: &gpui::App) -> Option<Contact> {
        if self.other_server(cx).is_none() {
            return Some(Contact {
                shown: SUPPORT.into(),
                link: format!("mailto:{SUPPORT}"),
            });
        }
        let link = self.legal("contact", cx)?;
        let shown = link
            .split_once("://")
            .map_or(link.as_str(), |(_, rest)| rest)
            .trim_end_matches('/')
            .to_owned();
        Some(Contact { shown, link })
    }

    /// The pages a new account accepts, those the server in use has:
    /// terms, community guidelines, privacy policy.
    fn rules(&self, cx: &gpui::App) -> [Option<String>; 3] {
        ["terms_of_service", "guidelines", "privacy_policy"].map(|name| self.legal(name, cx))
    }

    /// FlowVerify's first step: ask whether the link needs a password, then
    /// confirm it.
    fn start_verify(&mut self, token: String, window: &mut Window, cx: &mut Context<Self>) {
        self.request(
            AuthRequest::VerifyInfo {
                token: token.clone(),
            },
            window,
            cx,
            move |this, info, window, cx| {
                let needs_password = info
                    .ok()
                    .and_then(|v| v.get("needs_password").and_then(Value::as_bool))
                    == Some(true);
                if needs_password {
                    if let Flow::Verify { state, .. } = &mut this.flow {
                        *state = Verify::Password;
                    }
                    return;
                }
                this.request(
                    AuthRequest::Verify {
                        token,
                        password: None,
                    },
                    window,
                    cx,
                    |this, result, _, _| this.verified(result),
                );
            },
        );
    }

    fn verified(&mut self, result: Result<Value, ApiError>) {
        if let Flow::Verify { state, .. } = &mut self.flow {
            *state = match result {
                Ok(v) => Verify::Success {
                    ticket: v
                        .pointer("/ticket/token")
                        .and_then(Value::as_str)
                        .map(str::to_owned),
                    login_error: None,
                },
                Err(e) => Verify::Error {
                    bad_link: error_kind(&e).as_deref() == Some("InvalidToken"),
                    message: error_text(&e),
                },
            };
        }
    }

    /// Checks the fields of the open form like the web's `Form` does,
    /// marks the problems and returns false when there are any.
    fn check(&mut self, fields: &[Field], cx: &mut Context<Self>) -> bool {
        self.problems.clear();
        for field in fields {
            let problem = match field {
                Field::Consent => (!self.consent)
                    .then(|| t("Tick the box to accept before you continue.").into_owned()),
                _ => {
                    let value = self.input_of(*field).read(cx).value().to_string();
                    let value = if matches!(field, Field::Email | Field::Invite) {
                        value.trim().to_owned()
                    } else {
                        value
                    };
                    if value.is_empty() {
                        Some(t("Please fill in this field.").into_owned())
                    } else if *field == Field::Email && !super::looks_like_email(&value) {
                        Some(t("Enter a valid email address.").into_owned())
                    } else if *field == Field::NewPassword
                        && value.chars().count() < super::MIN_PASSWORD
                    {
                        Some(zrzur_i18n::t_args(
                            "Use at least {minimum} characters.",
                            &[("minimum", zrzur_i18n::Arg::Int(super::MIN_PASSWORD as i64))],
                        ))
                    } else {
                        None
                    }
                }
            };
            if let Some(problem) = problem {
                self.problems.push((*field, problem));
            }
        }
        cx.notify();
        self.problems.is_empty()
    }

    pub(in crate::ui) fn input_of(&self, field: Field) -> &Entity<InputState> {
        match field {
            Field::Email => &self.email,
            Field::Password => &self.password,
            Field::NewPassword => &self.new_password,
            Field::Invite => &self.invite,
            Field::Code | Field::Consent => &self.code,
        }
    }

    /// The captcha is a web widget: where the instance asks for one, the
    /// step is finished in the browser (the same page of the web app).
    fn captcha_in_browser(&mut self, path: &str, cx: &mut Context<Self>) -> bool {
        if self.captcha {
            match self.web_page(path, cx) {
                Some(page) => cx.open_url(&page),
                None => self.error = Some(t("Something went wrong.").into_owned()),
            }
            return true;
        }
        false
    }

    /// The primary action of the open flow (Enter in a field, the button).
    pub(in crate::ui) fn submit_flow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let email = self.email.read(cx).value().trim().to_owned();
        let new_password = self.new_password.read(cx).value().to_string();
        match &self.flow {
            Flow::Create { .. } => {
                // what another server asks of a new account (its rules, an
                // invite, a captcha) has to be known first
                if self.config.is_none()
                    && let Some(host) = self.other_server(cx)
                {
                    self.error = Some(super::super::login_server::unreachable_text(&host));
                    Self::load_config(self.state.clone(), cx);
                    cx.notify();
                    return;
                }
                let mut fields = vec![Field::Email, Field::NewPassword];
                if self.invite_only {
                    fields.push(Field::Invite);
                }
                if self.rules(cx).iter().any(Option::is_some) {
                    fields.push(Field::Consent);
                }
                if !self.check(&fields, cx) || self.captcha_in_browser("/login/create", cx) {
                    return;
                }
                let invite = self.invite.read(cx).value().trim().to_owned();
                let request = AuthRequest::CreateAccount {
                    email: email.clone(),
                    password: new_password.clone(),
                    invite: (self.invite_only && !invite.is_empty()).then_some(invite),
                };
                self.busy = true;
                let email_on = self.email_on;
                self.request(request, window, cx, move |this, result, window, cx| {
                    match result {
                        Err(e) => this.error = Some(error_text(&e)),
                        // without e-mail the account is ready: log straight in
                        Ok(_) if !email_on => {
                            this.flow = Flow::Login;
                            this.log_in(
                                json!({ "email": email, "password": new_password }),
                                window,
                                cx,
                            );
                        }
                        Ok(_) => this.navigate(
                            Route::Check {
                                email,
                                reset: false,
                            },
                            window,
                            cx,
                        ),
                    }
                });
            }
            Flow::Reset | Flow::Resend => {
                let reset = matches!(self.flow, Flow::Reset);
                let path = if reset {
                    "/login/reset"
                } else {
                    "/login/resend"
                };
                if !self.check(&[Field::Email], cx) || self.captcha_in_browser(path, cx) {
                    return;
                }
                self.busy = true;
                let request = if reset {
                    AuthRequest::SendPasswordReset {
                        email: email.clone(),
                    }
                } else {
                    AuthRequest::ResendVerification {
                        email: email.clone(),
                    }
                };
                self.request(
                    request,
                    window,
                    cx,
                    move |this, result, window, cx| match result {
                        Err(e) => this.error = Some(error_text(&e)),
                        Ok(_) => this.navigate(Route::Check { email, reset }, window, cx),
                    },
                );
            }
            Flow::ConfirmReset { token } => {
                let token = token.clone();
                if !self.check(&[Field::NewPassword], cx) {
                    return;
                }
                self.busy = true;
                let request = AuthRequest::ResetPassword {
                    token,
                    password: new_password.clone(),
                };
                self.request(
                    request,
                    window,
                    cx,
                    |this, result, window, cx| match result {
                        Err(e) => this.error = Some(error_text(&e)),
                        Ok(_) => this.navigate(Route::Login, window, cx),
                    },
                );
            }
            Flow::Verify {
                token,
                state: Verify::Password,
            } => {
                let request = AuthRequest::Verify {
                    token: token.clone(),
                    password: Some(new_password.clone()),
                };
                if !self.check(&[Field::NewPassword], cx) {
                    return;
                }
                self.busy = true;
                self.request(request, window, cx, |this, result, _, _| match result {
                    Err(e) => this.error = Some(error_text(&e)),
                    ok => this.verified(ok),
                });
            }
            _ => {}
        }
    }

    /// FlowVerify "Continue to app": logs in with the ticket of the link.
    fn continue_with_ticket(
        &mut self,
        _: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Flow::Verify {
            state:
                Verify::Success {
                    ticket: Some(ticket),
                    ..
                },
            ..
        } = &self.flow
        else {
            return;
        };
        if self.busy {
            return;
        }
        let body = json!({ "mfa_ticket": ticket });
        self.log_in(body, window, cx);
    }

    /// FlowRevertEmail "Take my account back".
    fn take_back(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Flow::RevertEmail {
            id,
            token,
            state: Revert::Ask,
        } = &self.flow
        else {
            return;
        };
        if self.busy {
            return;
        }
        let request = AuthRequest::RevertEmail {
            id: id.clone(),
            token: token.clone(),
        };
        self.busy = true;
        cx.notify();
        self.request(request, window, cx, |this, result, _, _| {
            if let Flow::RevertEmail { state, .. } = &mut this.flow {
                *state = match result {
                    Ok(_) => Revert::Done,
                    Err(e) => Revert::Error {
                        kind: error_kind(&e),
                        message: error_text(&e),
                    },
                };
            }
        });
    }

    /// FlowConfirmChange "Confirm" / "Decline".
    fn answer_change(&mut self, accept: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Flow::ConfirmChange {
            token,
            state: Change::Open { two_factor, .. },
        } = &mut self.flow
        else {
            return;
        };
        if self.busy {
            return;
        }
        let two_factor = *two_factor;
        let request = AuthRequest::AnswerChangeRequest {
            token: token.clone(),
            accept,
        };
        self.busy = true;
        cx.notify();
        self.request(request, window, cx, move |this, result, _, _| {
            if let Flow::ConfirmChange { state, .. } = &mut this.flow {
                match result {
                    Ok(_) => {
                        *state = Change::Done {
                            accepted: accept,
                            two_factor,
                        }
                    }
                    Err(_) => {
                        if let Change::Open { failed, .. } = state {
                            *failed = true;
                        }
                    }
                }
            }
        });
    }

    /// FlowRestricted "Keep my account": the same sign-in again, now
    /// cancelling the deletion.
    fn keep_account(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        // (lane passkey) after a passkey sign-in the passkey is asked again
        if self.passkey_last {
            self.flow = Flow::Login;
            self.passkey_sign_in(true, window, cx);
            return;
        }
        let email = self.email.read(cx).value().trim().to_owned();
        let password = self.password.read(cx).value().to_string();
        if email.is_empty() || password.is_empty() {
            self.flow = Flow::Login;
            cx.notify();
            return;
        }
        self.log_in(
            json!({ "email": email, "password": password, "keep_account": true }),
            window,
            cx,
        );
    }

    fn back_to_login(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.navigate(Route::Login, window, cx);
    }

    fn back_to_form(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        // FlowRestricted's "Back to sign in": the form as it was
        self.flow = Flow::Login;
        self.error = None;
        cx.notify();
    }

    // ------------------------------------------------------------ drawing

    /// `FlowText`: 15/24 (26 in Arabic), the secondary text colour.
    pub(in crate::ui) fn flow_text(&self, p: &Palette, rtl: bool, s: &str, window: &Window) -> Div {
        let align = if rtl {
            gpui::TextAlign::Right
        } else {
            gpui::TextAlign::Left
        };
        div()
            .w_full()
            .flex()
            .flex_col()
            .when(rtl, |d| d.items_end())
            .child(super::super::paragraph(
                s,
                15.,
                if rtl { 26. } else { 24. },
                FontWeight::NORMAL,
                p.fg_secondary,
                400.,
                align,
                window,
            ))
    }

    /// `FlowActions`: "Back" at the inline start, then the main action.
    pub(in crate::ui) fn actions(
        &mut self,
        _p: &Palette,
        rtl: bool,
        back: Option<AnyElement>,
        main: Option<AnyElement>,
    ) -> Div {
        row(rtl)
            .w_full()
            .mt(px(8.))
            .gap(px(12.))
            .items_center()
            .children(back)
            .children(main)
    }

    /// The way back of `FlowActions` (an arrow and "Back").
    pub(in crate::ui) fn back_button(
        &mut self,
        p: &Palette,
        rtl: bool,
        label: String,
        on_click: impl Fn(&mut Self, &ClickEvent, &mut Window, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let arrow = self.art.icon(
            if rtl { "arrow-right" } else { "arrow-left" },
            18.,
            p.fg_secondary,
            0.,
            0.,
        );
        row(rtl)
            .id("auth-back")
            .flex_none()
            .items_center()
            .justify_center()
            .gap(px(6.))
            .min_h(px(48.))
            .px(px(12.))
            .rounded(px(12.))
            .cursor_pointer()
            .hover(|s| s.bg(p.hover))
            .child(picture(arrow, 18.))
            .child(text(label, 15., 22., FontWeight::MEDIUM, p.fg_secondary).whitespace_nowrap())
            .on_click(cx.listener(on_click))
            .into_any_element()
    }

    /// The `Button variant="text"` of FlowConfirmChange.
    fn text_button(
        &mut self,
        id: &'static str,
        p: &Palette,
        label: String,
        on_click: impl Fn(&mut Self, &ClickEvent, &mut Window, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        crate::ui::kit::hrow()
            .id(id)
            .w_full()
            .h(px(40.))
            .px(px(16.))
            .items_center()
            .justify_center()
            .rounded(px(10.))
            .text_size(px(14.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(p.accent_text)
            .cursor_pointer()
            .hover(|s| s.bg(p.hover))
            .child(label)
            .on_click(cx.listener(on_click))
            .into_any_element()
    }

    /// A password field with its notes (`PasswordField` of `Form.tsx`):
    /// the eye, "Caps Lock is on" while it has focus, and for a new
    /// password the four-bar strength meter.
    pub(in crate::ui) fn password_field(
        &mut self,
        id: &'static str,
        p: &Palette,
        rtl: bool,
        field: Field,
        aside: Option<AnyElement>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let input = self.input_of(field).clone();
        let masked = input.read(cx).presentation().is_masked();
        let eye = self.art.icon(
            if masked { "eye" } else { "eye-slash" },
            18.,
            p.fg_muted,
            0.,
            0.,
        );
        let toggle_input = input.clone();
        let toggle = div()
            .id((id, 1usize))
            .flex()
            .flex_none()
            .size(px(40.))
            .when(rtl, |d| d.ml(px(-8.)))
            .when(!rtl, |d| d.mr(px(-8.)))
            .items_center()
            .justify_center()
            .rounded(px(10.))
            .cursor_pointer()
            .hover(|s| s.bg(p.hover))
            .child(picture(eye, 18.))
            .on_click(move |_, window, cx| {
                toggle_input.update(cx, |s, cx| s.toggle_masked(window, cx))
            })
            .into_any_element();
        let label = if field == Field::NewPassword {
            t("New password")
        } else {
            t("Password")
        }
        .into_owned();
        let problem = self.problem(field);
        let focused = self.focused(&input, window, cx);
        let boxed = self.field(
            id,
            p,
            rtl,
            label,
            aside,
            &input,
            Some(toggle),
            problem,
            window,
            cx,
        );
        let caps = (focused && window.capslock().on).then(|| {
            // (lane icons) Form.tsx CapsNote: `warning` (the triangle), 14
            row(rtl)
                .items_center()
                .gap(px(6.))
                .child(crate::ui::kit::icon::icon("warning", 14., p.warning))
                .child(text(
                    t("Caps Lock is on").into_owned(),
                    13.,
                    20.,
                    FontWeight::SEMIBOLD,
                    p.warning,
                ))
        });
        let strength = if field == Field::NewPassword {
            password_strength(&input.read(cx).value())
        } else {
            0
        };
        let meter = (strength > 0).then(|| {
            let on = match strength {
                1 => p.error,
                2 => p.warning,
                _ => p.success,
            };
            let words = [t("Weak"), t("Fair"), t("Good"), t("Strong")];
            let word = words[(strength - 1) as usize].clone().into_owned();
            row(rtl)
                .items_center()
                .gap(px(10.))
                .child(row(rtl).flex_1().gap(px(4.)).children((1..=4u8).map(|bar| {
                    div()
                        .flex_1()
                        .h(px(4.))
                        .rounded(px(999.))
                        .bg(if bar <= strength {
                            on
                        } else {
                            gpui::white().opacity(0.06)
                        })
                })))
                .child(
                    div()
                        .min_w(px(56.))
                        .flex()
                        .when(rtl, |d| d.justify_start())
                        .when(!rtl, |d| d.justify_end())
                        .child(text(word, 12., 18., FontWeight::SEMIBOLD, p.fg_primary)),
                )
        });
        // the web's `aria-live` box is always there (an empty one still takes the 8 px gap)
        v_flex()
            .w_full()
            .gap(px(8.))
            .child(boxed)
            .child(div().children(caps))
            .children(meter)
    }

    /// A plain text field (email, invite code).
    fn plain_field(
        &mut self,
        id: &'static str,
        p: &Palette,
        rtl: bool,
        field: Field,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let input = self.input_of(field).clone();
        let label = match field {
            Field::Invite => t("Invite code"),
            _ => t("Email"),
        }
        .into_owned();
        let problem = self.problem(field);
        self.field(id, p, rtl, label, None, &input, None, problem, window, cx)
    }

    /// `SignUpConsent`: the box above "Create account".
    fn consent_box(
        &mut self,
        p: &Palette,
        rtl: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let on = self.consent;
        let problem = self.problem(Field::Consent);
        let check = self.art.icon("check", 14., gpui::white(), 0., 0.);
        let square = div()
            .id("auth-consent")
            .flex()
            .flex_none()
            .size(px(20.))
            .items_center()
            .justify_center()
            .rounded(px(6.))
            .border_1()
            .border_color(if on {
                gpui::transparent_black()
            } else if problem.is_some() {
                p.error
            } else {
                p.slate2
            })
            .bg(if on { p.accent } else { p.field })
            .cursor_pointer()
            .hover(|s| if on { s } else { s.border_color(p.fg_muted) })
            .when(on, |d| d.child(picture(check, 14.)))
            .on_click(cx.listener(|this, _, _, cx| {
                this.consent = !this.consent;
                this.problems.retain(|(f, _)| *f != Field::Consent);
                cx.notify();
            }));
        let words = match self.rules(cx) {
            [Some(terms), Some(guidelines), Some(privacy)] => rich(
                &t(
                    "I accept the <0>Terms of Service</0> and the <1>Community Guidelines</1> and have read the <2>Privacy Policy</2>.",
                ),
                14.,
                20.,
                p.fg_secondary,
                p.accent_text,
                vec![terms, guidelines, privacy],
                rtl,
            ),
            // another server: the pages it has, by name
            [terms, guidelines, privacy] => {
                let host = self.other_server(cx).unwrap_or_default();
                let line = zrzur_i18n::t_args(
                    "I accept the rules of {host}.",
                    &[("host", arg(format!("\u{2068}{host}\u{2069}")))],
                );
                let pages = [
                    ("auth-rules-terms", t("Terms"), terms),
                    ("auth-rules-guidelines", t("Guidelines"), guidelines),
                    ("auth-rules-privacy", t("Privacy"), privacy),
                ];
                v_flex()
                    .gap(px(4.))
                    .child(
                        div()
                            .w_full()
                            .text_size(px(14.))
                            .line_height(px(20.))
                            .text_color(p.fg_secondary)
                            .when(rtl, |d| d.text_right())
                            .child(crate::ui::dir_text::says(&line)),
                    )
                    .child(row(rtl).w_full().flex_wrap().gap_x(px(16.)).children(
                        pages.into_iter().filter_map(|(id, name, url)| {
                            let url = url?;
                            Some(
                                Self::help_link(id, p, name.into_owned())
                                    .on_click(move |_, _, cx| cx.open_url(&url)),
                            )
                        }),
                    ))
            }
        };
        v_flex()
            .w_full()
            .gap(px(6.))
            .child(
                row(rtl)
                    .items_start()
                    .gap(px(12.))
                    .child(square)
                    .child(words.flex_1().min_w_0()),
            )
            .children(problem.map(|m| {
                row(rtl)
                    .when(rtl, |d| d.pr(px(32.)))
                    .when(!rtl, |d| d.pl(px(32.)))
                    .child(text(m, 12., 16., FontWeight::SEMIBOLD, p.error))
            }))
    }

    /// The card of every flow but the login form.
    pub(in crate::ui) fn flow_card(
        &mut self,
        p: &Palette,
        rtl: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let ar = rtl;
        let card = v_flex().w_full().max_w(px(400.)).gap(px(28.));
        let busy = self.busy;
        let flow = std::mem::replace(&mut self.flow, Flow::Login);
        let card = match &flow {
            Flow::Login | Flow::Invite { .. } => card,
            Flow::Create { .. } => {
                let email = self.plain_field("auth-email", p, rtl, Field::Email, window, cx);
                let password = self.password_field(
                    "auth-new-password",
                    p,
                    rtl,
                    Field::NewPassword,
                    None,
                    window,
                    cx,
                );
                let invite = self
                    .invite_only
                    .then(|| self.plain_field("auth-invite", p, rtl, Field::Invite, window, cx));
                let consent = self
                    .rules(cx)
                    .iter()
                    .any(Option::is_some)
                    .then(|| self.consent_box(p, rtl, cx).into_any_element());
                let error = self.error_box(p, rtl);
                let server = self.server_line(p, rtl, cx);
                let button = self.primary_button(p, t("Create account").into_owned(), cx);
                card.child(self.heading(
                    p,
                    ar,
                    t("Create account").into_owned(),
                    Some(t("Set up your account and make yourself at home.").into_owned()),
                    window,
                ))
                .child(
                    v_flex()
                        .w_full()
                        .gap(px(20.))
                        .child(email)
                        .child(password)
                        .children(invite)
                        .children(consent)
                        .children(error)
                        .child(server)
                        .child(self.actions(p, rtl, None, Some(button.into_any_element()))),
                )
                .child(self.account_switch(p, rtl, true, cx))
            }
            Flow::Reset | Flow::Resend => {
                let reset = matches!(flow, Flow::Reset);
                let email = self.plain_field("auth-email", p, rtl, Field::Email, window, cx);
                let error = self.error_box(p, rtl);
                let back =
                    self.back_button(p, rtl, t("Back").into_owned(), Self::back_to_login, cx);
                let button = self.primary_button(
                    p,
                    if reset { t("Reset") } else { t("Resend") }.into_owned(),
                    cx,
                );
                let (title, subtitle) = if reset {
                    (
                        t("Reset password"),
                        t("We'll email you a secure link to choose a new password."),
                    )
                } else {
                    (
                        t("Resend verification"),
                        t("Enter your email and we'll send you a fresh link."),
                    )
                };
                card.child(self.heading(
                    p,
                    ar,
                    title.into_owned(),
                    Some(subtitle.into_owned()),
                    window,
                ))
                .child(
                    v_flex()
                        .w_full()
                        .gap(px(20.))
                        .child(email)
                        .children(error)
                        .child(self.actions(p, rtl, Some(back), Some(button.into_any_element()))),
                )
            }
            Flow::ConfirmReset { .. } => {
                let password = self.password_field(
                    "auth-new-password",
                    p,
                    rtl,
                    Field::NewPassword,
                    None,
                    window,
                    cx,
                );
                let error = self.error_box(p, rtl);
                let back =
                    self.back_button(p, rtl, t("Back").into_owned(), Self::back_to_login, cx);
                let button = self.primary_button(p, t("Reset").into_owned(), cx);
                card.child(self.heading(
                    p,
                    ar,
                    t("Reset password").into_owned(),
                    Some(t("Choose a new password for your Zrzur account.").into_owned()),
                    window,
                ))
                .child(
                    v_flex()
                        .w_full()
                        .gap(px(20.))
                        .child(password)
                        .children(error)
                        .child(self.actions(p, rtl, Some(back), Some(button.into_any_element()))),
                )
            }
            Flow::Check { email, reset } => {
                let subtitle = if *reset {
                    t(
                        "If an account uses this address, we've sent it a link to choose a new password. Please allow up to 10 minutes for it to arrive.",
                    )
                } else {
                    t(
                        "We've sent you a verification email. Please allow up to 10 minutes for it to arrive.",
                    )
                };
                let back =
                    self.back_button(p, rtl, t("Back").into_owned(), Self::back_to_login, cx);
                let provider = mail_provider(email).map(|(name, url)| {
                    self.action_button(
                        "auth-mail",
                        p,
                        tf("Open {0}", &[arg(name)]),
                        false,
                        move |_, _, _, cx| cx.open_url(&url),
                        cx,
                    )
                });
                card.child(self.heading(
                    p,
                    ar,
                    t("Check your email").into_owned(),
                    Some(subtitle.into_owned()),
                    window,
                ))
                .child(self.actions(p, rtl, Some(back), provider))
            }
            Flow::Verify { state, .. } => match state {
                Verify::Verifying => card.child(self.heading(
                    p,
                    ar,
                    t("Verifying your account…").into_owned(),
                    None,
                    window,
                )),
                Verify::Password => {
                    let password = self.password_field(
                        "auth-new-password",
                        p,
                        rtl,
                        Field::NewPassword,
                        None,
                        window,
                        cx,
                    );
                    let error = self.error_box(p, rtl);
                    let button = self.primary_button(p, t("Save and continue").into_owned(), cx);
                    card.child(self.heading(
                        p,
                        ar,
                        t("Choose a password").into_owned(),
                        Some(t("Your email is confirmed once you choose a password. You'll use it to log in on other devices.").into_owned()),
                        window,
                    ))
                    .child(
                        v_flex()
                            .w_full()
                            .gap(px(20.))
                            .child(password)
                            .children(error)
                            .child(self.actions(p, rtl, None, Some(button.into_any_element()))),
                    )
                }
                Verify::Error { bad_link, message } => {
                    let subtitle = if *bad_link {
                        t("This link is invalid or has already been used. Request a new one if your account still needs verifying.").into_owned()
                    } else {
                        message.clone()
                    };
                    let back =
                        self.back_button(p, rtl, t("Back").into_owned(), Self::back_to_login, cx);
                    let resend = self.action_button(
                        "auth-resend",
                        p,
                        t("Resend verification").into_owned(),
                        false,
                        |this, _, window, cx| this.navigate(Route::Resend, window, cx),
                        cx,
                    );
                    card.child(self.heading(
                        p,
                        ar,
                        t("Failed to verify!").into_owned(),
                        Some(subtitle),
                        window,
                    ))
                    .child(self.actions(p, rtl, Some(back), Some(resend)))
                }
                Verify::Success {
                    ticket,
                    login_error,
                } => {
                    let note = login_error
                        .as_ref()
                        .map(|e| self.flow_text(p, rtl, e, window));
                    let actions = if ticket.is_some() {
                        let back = self.back_button(
                            p,
                            rtl,
                            t("Back").into_owned(),
                            Self::back_to_login,
                            cx,
                        );
                        let go = self.action_button(
                            "auth-continue",
                            p,
                            t("Continue to app").into_owned(),
                            busy,
                            Self::continue_with_ticket,
                            cx,
                        );
                        self.actions(p, rtl, Some(back), Some(go))
                    } else {
                        let go = self.action_button(
                            "auth-login",
                            p,
                            t("Log in").into_owned(),
                            false,
                            Self::back_to_login,
                            cx,
                        );
                        self.actions(p, rtl, None, Some(go))
                    };
                    card.child(self.heading(
                        p,
                        ar,
                        t("Your account has been verified!").into_owned(),
                        None,
                        window,
                    ))
                    .children(note)
                    .child(actions)
                }
            },
            Flow::ConfirmChange { state, .. } => match state {
                Change::Loading => {
                    card.child(self.heading(p, ar, t("Please wait…").into_owned(), None, window))
                }
                Change::Invalid => {
                    let back = self.text_button(
                        "auth-back",
                        p,
                        t("Go back to login").into_owned(),
                        Self::back_to_login,
                        cx,
                    );
                    card.child(self.heading(
                        p,
                        ar,
                        t("This link no longer works").into_owned(),
                        Some(t("This link has expired, was already used, or was withdrawn. Nothing was changed. Contact Zrzur support if you still need help.").into_owned()),
                        window,
                    ))
                    .child(back)
                }
                Change::Open {
                    two_factor,
                    new_email,
                    reason,
                    failed,
                } => {
                    let title = if *two_factor {
                        t("Turn off two-factor authentication?")
                    } else {
                        t("Change your sign-in email?")
                    };
                    let address = new_email.as_ref().filter(|_| !*two_factor).map(|e| {
                        // an address reads left to right in every language
                        row(rtl).w_full().child(text(
                            e.clone(),
                            15.,
                            24.,
                            FontWeight::NORMAL,
                            p.fg_primary,
                        ))
                    });
                    let signed_out = two_factor.then(|| {
                        self.flow_text(p, rtl, &t("You'll be signed out on every device. You can turn two-factor on again in your settings."), window)
                    });
                    let reason = (!reason.is_empty())
                        .then(|| self.flow_text(p, auto_rtl(reason), reason, window));
                    let failed = failed.then(|| {
                        self.flow_text(
                            p,
                            rtl,
                            &t("That didn't work. Try again in a moment."),
                            window,
                        )
                        .text_color(p.error)
                    });
                    let confirm = self.action_button(
                        "auth-confirm",
                        p,
                        t("Confirm").into_owned(),
                        busy,
                        |this, _, window, cx| this.answer_change(true, window, cx),
                        cx,
                    );
                    let decline = self.text_button(
                        "auth-decline",
                        p,
                        t("Decline").into_owned(),
                        |this, _, window, cx| this.answer_change(false, window, cx),
                        cx,
                    );
                    card.child(self.heading(
                        p,
                        ar,
                        title.into_owned(),
                        Some(t("Nothing changes unless you confirm. If you didn't ask Zrzur for this, decline it and change your password.").into_owned()),
                        window,
                    ))
                    .children(address)
                    .children(signed_out)
                    .children(reason)
                    .children(failed)
                    .child(confirm)
                    .child(decline)
                }
                Change::Done {
                    accepted,
                    two_factor,
                } => {
                    let title = if !accepted {
                        t("Declined. Nothing was changed.")
                    } else if *two_factor {
                        t("Two-factor authentication is off. Sign in with your email and password.")
                    } else {
                        t(
                            "Almost done: open the link we sent to your new email to finish the change.",
                        )
                    };
                    let go = self.action_button(
                        "auth-login",
                        p,
                        t("Go to login").into_owned(),
                        false,
                        Self::back_to_login,
                        cx,
                    );
                    card.child(self.heading(p, ar, title.into_owned(), None, window))
                        .child(go)
                }
            },
            Flow::RevertEmail { state, .. } => match state {
                Revert::Done => {
                    let go = self.action_button(
                        "auth-login",
                        p,
                        t("Log in").into_owned(),
                        false,
                        Self::back_to_login,
                        cx,
                    );
                    card.child(self.heading(
                        p,
                        ar,
                        t("Your account is yours again").into_owned(),
                        Some(t("Your old e-mail address is back and every device is signed out. Check your inbox for the link to choose a new password.").into_owned()),
                        window,
                    ))
                    .child(self.actions(p, rtl, None, Some(go)))
                }
                Revert::Error { kind, message } => {
                    let body: Div = match (kind.as_deref(), self.contact(cx)) {
                        (Some("InvalidToken"), Some(to)) => rich(
                            &support(
                                "This link is invalid, has run out or was already used. If someone else changed your e-mail address, write to <0>{SUPPORT}</0>.",
                                &to.shown,
                            ),
                            15.,
                            if rtl { 28. } else { 24. },
                            p.fg_secondary,
                            p.accent_text,
                            vec![to.link],
                            rtl,
                        ),
                        (Some("InvalidOperation"), Some(to)) => rich(
                            &support(
                                "Another account uses this e-mail address now. Write to <0>{SUPPORT}</0> from this address and we'll help you.",
                                &to.shown,
                            ),
                            15.,
                            if rtl { 28. } else { 24. },
                            p.fg_secondary,
                            p.accent_text,
                            vec![to.link],
                            rtl,
                        ),
                        _ => self.flow_text(p, rtl, message, window),
                    };
                    let back =
                        self.back_button(p, rtl, t("Back").into_owned(), Self::back_to_login, cx);
                    card.child(
                        v_flex()
                            .w_full()
                            .gap(px(8.))
                            .child(self.heading(
                                p,
                                ar,
                                t("We couldn't take your account back").into_owned(),
                                None,
                                window,
                            ))
                            .child(body),
                    )
                    .child(self.actions(p, rtl, Some(back), None))
                }
                Revert::Ask => {
                    let back =
                        self.back_button(p, rtl, t("Back").into_owned(), Self::back_to_login, cx);
                    let go = self.action_button(
                        "auth-take-back",
                        p,
                        t("Take my account back").into_owned(),
                        busy,
                        Self::take_back,
                        cx,
                    );
                    card.child(self.heading(
                        p,
                        ar,
                        t("Wasn't it you who changed your e-mail?").into_owned(),
                        Some(t("Your old e-mail address goes back on the account, every device is signed out, the current password stops working, two-factor sign-in and passkeys added since the change are removed, and we send a link to this address to choose a new password.").into_owned()),
                        window,
                    ))
                    .child(self.flow_text(p, rtl, &t("Only do this if you didn't change the address yourself."), window))
                    .child(self.actions(p, rtl, Some(back), Some(go)))
                }
            },
            Flow::Delete { state } => {
                let status = match state {
                    Deleted::Waiting => t("Please wait…"),
                    Deleted::Error => t("Something went wrong. Please contact support."),
                    Deleted::Done => t("Your account has been queued for deletion."),
                };
                card.child(self.heading(p, ar, t("Delete account").into_owned(), None, window))
                    .child(self.flow_text(p, rtl, &status, window))
            }
            Flow::Restricted(r) => self.restricted(card, p, rtl, r, window, cx),
        };
        self.flow = flow;
        card
    }

    /// `FlowRestricted`: why a banned, suspended or closed account cannot
    /// sign in, or "Keep my account" for one waiting to be deleted.
    fn restricted(
        &mut self,
        card: Div,
        p: &Palette,
        rtl: bool,
        r: &Restriction,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let ar = rtl;
        let until = r
            .until
            .as_deref()
            .and_then(|u| chrono::DateTime::parse_from_rfc3339(u).ok())
            .map(|d| full_date(d).replace(' ', "\u{a0}"));
        if r.kind == "DeletionScheduled" {
            let subtitle = match &until {
                Some(u) => zrzur_i18n::t_args(
                    "This account will be deleted on {0}. Keep it, and everything stays as it was.",
                    &[("0", arg(u.clone()))],
                ),
                None => t(
                    "You asked us to delete this account. Keep it, and everything stays as it was.",
                )
                .into_owned(),
            };
            let back = self.back_button(
                p,
                rtl,
                t("Back to sign in").into_owned(),
                Self::back_to_form,
                cx,
            );
            let keep = self.action_button(
                "auth-keep",
                p,
                t("Keep my account").into_owned(),
                self.busy,
                Self::keep_account,
                cx,
            );
            return card
                .child(self.heading(
                    p,
                    ar,
                    t("Your account is waiting to be deleted").into_owned(),
                    Some(subtitle),
                    window,
                ))
                .child(self.actions(p, rtl, Some(back), Some(keep)));
        }
        let own = self.other_server(cx).is_none();
        let (title, subtitle) = match r.kind.as_str() {
            "Banned" if own => (
                t("Your account is banned").into_owned(),
                t("Zrzur closed this account for breaking the Community Guidelines.").into_owned(),
            ),
            "Suspended" => (
                t("Your account is suspended").into_owned(),
                match &until {
                    Some(u) => zrzur_i18n::t_args(
                        "You can sign in again on {0}.",
                        &[("0", arg(u.clone()))],
                    ),
                    None => t("You can't use Zrzur for a while.").into_owned(),
                },
            ),
            _ => (
                t("Your account is closed").into_owned(),
                t("This account can't be used right now.").into_owned(),
            ),
        };
        let entry = |label: String, value: AnyElement| {
            v_flex()
                .gap(px(4.))
                .when(rtl, |d| d.items_end())
                .child(text(
                    label.to_uppercase(),
                    12.,
                    16.,
                    FontWeight::SEMIBOLD,
                    p.fg_muted,
                ))
                .child(value)
        };
        let mut entries: Vec<AnyElement> = Vec::new();
        if let Some(reason) = &r.reason {
            entries.push(
                entry(
                    t("Reason").into_owned(),
                    self.flow_text(p, auto_rtl(reason), reason, window)
                        .text_color(p.fg_primary)
                        .into_any_element(),
                )
                .into_any_element(),
            );
        }
        if let Some(reference) = &r.reference {
            let code = div()
                .px(px(6.))
                .py(px(2.))
                .rounded(px(6.))
                .bg(gpui::white().opacity(0.06))
                .font_family(crate::ui::reading::code_font())
                .text_size(px(14.))
                .text_color(p.fg_primary)
                .child(reference.clone());
            entries.push(
                entry(t("Reference").into_owned(), code.into_any_element()).into_any_element(),
            );
        }
        let details = (!entries.is_empty()).then(|| {
            v_flex()
                .w_full()
                .gap(px(12.))
                .p(px(16.))
                .rounded(px(12.))
                .bg(p.field)
                .border_1()
                .border_color(hairline(p, 0.08))
                .children(entries)
        });
        // how another server handles appeals is not ours to promise
        let help = self.contact(cx).map(|to| {
            if r.appealable == Some(false) || !own {
                (support("Questions? Write to <0>{SUPPORT}</0>.", &to.shown), to.link)
            } else if let Some(reference) = &r.reference {
                (
                    support("Think this is a mistake? Write to <0>{SUPPORT}</0> with the reference above. A person reviews every appeal.", &to.shown),
                    format!("{}?subject={}", to.link, encode(&format!("Appeal {reference}"))),
                )
            } else {
                (support("Think this is a mistake? Write to <0>{SUPPORT}</0>. A person reviews every appeal.", &to.shown), to.link)
            }
        });
        let guidelines = self.legal("guidelines", cx);
        let line = 15. * 1.55;
        let help = v_flex()
            .w_full()
            .when(rtl, |d| d.items_end())
            .children(help.map(|(words, link)| {
                rich(
                    &words,
                    15.,
                    line,
                    p.fg_muted,
                    p.accent_text,
                    vec![link],
                    rtl,
                )
            }))
            .children(guidelines.map(|url| {
                div()
                    .id("auth-guidelines")
                    .mt(px(12.))
                    .text_size(px(15.))
                    .line_height(px(line))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.accent_text)
                    .underline()
                    .cursor_pointer()
                    .child(t("Read the Community Guidelines").into_owned())
                    .on_click(move |_, _, cx| cx.open_url(&url))
            }));
        let back = self.action_button(
            "auth-back-to-sign-in",
            p,
            t("Back to sign in").into_owned(),
            false,
            Self::back_to_form,
            cx,
        );
        card.child(self.heading(p, ar, title, Some(subtitle), window))
            .children(details)
            .child(help)
            .child(self.actions(p, rtl, None, Some(back)))
    }
}

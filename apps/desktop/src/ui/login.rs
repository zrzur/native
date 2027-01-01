//! The signed-out page: the web's `components/auth/src/AuthPage.tsx`
//! around `flows/FlowLogin.tsx` and `FlowMfaStep.tsx` — email and password,
//! then the second step when the account has one (authenticator code or
//! recovery code). The other flows (create, reset, verify, …) are in
//! `auth/`, one route each. Every size and colour is the web's (`Flow.tsx`'s
//! `FlowBase`, the page's own styles); the showcase panel on wide windows
//! is drawn from the same SVGs (`login_art.rs`).

use std::sync::Arc;

use gpui::{
    AnyElement, AppContext, ClickEvent, Context, Div, Entity, FontWeight, Hsla, Image, IntoElement,
    ParentElement, Render, SharedString, Stateful, Styled, Subscription, TextAlign, Window, div,
    img, prelude::*, px, relative,
};
use gpui_component::input::{Input, InputEvent, InputState};
use gpui_component::{Sizable as _, v_flex};
use serde_json::json;
use zrzur_core::ApiError;
use zrzur_core::models as v0;
use zrzur_i18n::{Locale, t};

use super::colors;
#[path = "login_art.rs"]
mod login_art;
use login_art::{Art, Cell, SHOWCASE_GLOW, mix, pattern};
#[path = "auth/mod.rs"]
pub mod auth;
// lane passkey: "Sign in with a passkey" (FlowLogin `passkeySignIn`)
#[path = "login_passkey.rs"]
mod login_passkey;
// lane qr: "Sign in with your phone" (proposal 0058 D2)
#[path = "login_qr.rs"]
mod login_qr;
// proposal 0087, point 1: the address of a community's own server
#[path = "login_server.rs"]
mod login_server;
use crate::runtime::run;
use crate::state::AppState;
use crate::theme::Palette;
use auth::{Flow, Route};

enum Step {
    Password,
    Mfa {
        ticket: String,
        recovery: bool,
        can_switch: bool,
    },
}

/// The fields of the flows' forms (a problem message belongs to one).
#[derive(Clone, Copy, PartialEq, Debug)]
enum Field {
    Email,
    Password,
    NewPassword,
    Invite,
    Code,
    Consent,
}

pub struct LoginView {
    state: Entity<AppState>,
    email: Entity<InputState>,
    password: Entity<InputState>,
    code: Entity<InputState>,
    new_password: Entity<InputState>,
    invite: Entity<InputState>,
    /// the sign-up box is ticked
    consent: bool,
    /// the open page of the flows
    flow: Flow,
    step: Step,
    busy: bool,
    error: Option<String>,
    problems: Vec<(Field, String)>,
    /// the instance's `features`: a captcha is asked, accounts need an
    /// invite code, e-mail is sent
    captcha: bool,
    invite_only: bool,
    email_on: bool,
    /// `features.join_by_link`, and the file server for the invite page
    join_by_link: bool,
    files: Option<String>,
    /// the server's whole answer: its web app, its terms, its contact
    config: Option<zrzur_core::InstanceConfig>,
    art: Art,
    cells: Vec<Cell>,
    /// (lane passkey) the instance's `app` address where passkeys work
    /// (`passkeysSupported()`), why the last passkey sign-in failed, and
    /// whether the last sign-in was a passkey ("Keep my account" asks again)
    passkey_app: Option<String>,
    passkey_error: Option<String>,
    passkey_last: bool,
    /// (lane qr) the "Sign in with your phone" panel while it is open, and
    /// the count that stops an old panel's claims
    qr: Option<login_qr::QrPanel>,
    qr_generation: u64,
    /// (secfix) the server is Zrzur's own, or the person agreed to sign in
    /// to this other one ([`crate::session::server_approved`]); until then
    /// the page asks first and nothing is sent there
    server_ok: bool,
    /// (G-194, G-195) the steps after signing in (auth/steps.rs): the
    /// username field, the month and year of birth, and the under-16
    /// answer waiting for "Continue"
    username: Entity<InputState>,
    birth: Entity<crate::ui::settings::birth_month::BirthMonthField>,
    confirm_under16: Option<String>,
    _subs: Vec<Subscription>,
}

/// The web's page colours that are not in the palette: the field hairline
/// (`--z-field-border`, the text colour at 10 %), the separator above
/// "New to Zrzur?" (8 %), the showcase rim (white 6 %), the wash behind a
/// server error (`--z-danger-muted`).
fn hairline(p: &Palette, share: f32) -> Hsla {
    p.fg_primary.opacity(share)
}

/// Icon colour of the top bar: `color-mix(currentColor 82%, --z-icon-accent)`
/// over the muted text colour.
fn quiet_icon(p: &Palette) -> Hsla {
    mix(p.fg_muted, p.fg_secondary, 0.82)
}

const SOURCE_CODE_URL: &str = "https://github.com/zrzur";

impl LoginView {
    pub fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let email =
            cx.new(|cx| InputState::new(window, cx).placeholder(t("Your email").into_owned()));
        let password = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(t("Your password").into_owned())
                .masked(true)
        });
        let code = cx.new(|cx| InputState::new(window, cx).placeholder("000000"));
        let new_password = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(t("At least 10 characters").into_owned())
                .masked(true)
        });
        let invite = cx
            .new(|cx| InputState::new(window, cx).placeholder(t("Your invite code").into_owned()));
        let enter = |this: &mut Self,
                     input: &Entity<InputState>,
                     ev: &InputEvent,
                     window: &mut Window,
                     cx: &mut Context<Self>| {
            match ev {
                InputEvent::PressEnter { .. } => this.submit(window, cx),
                InputEvent::Change => {
                    // a problem goes once its field is changed
                    let field = [
                        Field::Email,
                        Field::Password,
                        Field::NewPassword,
                        Field::Invite,
                        Field::Code,
                    ]
                    .into_iter()
                    .find(|f| this.input_of(*f) == input);
                    this.problems.retain(|(f, _)| Some(*f) != field);
                    cx.notify();
                }
                InputEvent::Focus | InputEvent::Blur => cx.notify(),
            }
        };
        let subs = vec![
            cx.subscribe_in(&email, window, enter),
            cx.subscribe_in(&password, window, enter),
            cx.subscribe_in(&code, window, enter),
            cx.subscribe_in(&new_password, window, enter),
            cx.subscribe_in(&invite, window, enter),
        ];
        let (username, birth, step_subs) = auth::steps::inputs(window, cx);
        auth::dev_link();
        let server_ok = crate::session::server_approved(&state.read(cx).api_base);
        if server_ok {
            Self::load_config(state.clone(), cx);
        }
        Self {
            state,
            email,
            password,
            code,
            new_password,
            invite,
            consent: false,
            flow: Flow::Login,
            step: Step::Password,
            busy: false,
            error: None,
            problems: Vec::new(),
            captcha: false,
            invite_only: false,
            email_on: true,
            join_by_link: false,
            files: None,
            config: None,
            art: Art::default(),
            cells: pattern(),
            passkey_app: None,
            passkey_error: None,
            passkey_last: false,
            qr: None,
            qr_generation: 0,
            server_ok,
            username,
            birth,
            confirm_under16: None,
            _subs: subs.into_iter().chain(step_subs).collect(),
        }
    }

    /// What the instance asks of a new account (`GET /`).
    fn load_config(state: Entity<AppState>, cx: &mut Context<Self>) {
        let base = state.read(cx).api_base.clone();
        cx.spawn(async move |this, cx| {
            let config = run({
                let base = base.clone();
                async move { zrzur_core::Api::new(&base).config().await }
            })
            .await;
            if let Ok(Ok(config)) = config {
                let _ = this.update(cx, |this, cx| {
                    // the answer of a server left meanwhile
                    if this.state.read(cx).api_base != base {
                        return;
                    }
                    this.captcha = config.captcha_key().is_some_and(|k| !k.is_empty());
                    this.invite_only = config.feature("invite_only");
                    this.email_on = config
                        .features
                        .get("email")
                        .and_then(serde_json::Value::as_bool)
                        .unwrap_or(true);
                    this.join_by_link = config.feature("join_by_link");
                    this.files = config.files_url();
                    this.passkey_app =
                        Some(config.app.clone()).filter(|a| super::passkey_flow::supported(a));
                    this.config = Some(config);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// (secfix) The host of the server signed in to, when it is not
    /// Zrzur's own (shown on every step of the page).
    fn other_server(&self, cx: &gpui::App) -> Option<String> {
        let base = self.state.read(cx).api_base.clone();
        if zrzur_core::accounts::is_default_server(&base) {
            return None;
        }
        Some(zrzur_core::own_server::shown_host(&base))
    }

    /// The person chose the server to sign in to ([`login_server`]): the
    /// form starts anew, so nothing typed or answered for the one before
    /// reaches it.
    pub(super) fn change_server(&mut self, api: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.state.update(cx, |s, cx| s.choose_server(api, cx));
        // an invite kept for after signing in belongs to the server before
        let _ = auth::take_pending_invite();
        self.server_ok = true;
        self.captcha = false;
        self.invite_only = false;
        self.email_on = true;
        self.join_by_link = false;
        self.files = None;
        self.config = None;
        self.passkey_app = None;
        self.passkey_error = None;
        self.passkey_last = false;
        let to = if matches!(self.flow, Flow::Create { .. }) {
            Route::Create { code: None }
        } else {
            Route::Login
        };
        self.navigate(to, window, cx);
        Self::load_config(self.state.clone(), cx);
    }

    /// A page of the web app of the server in use.
    fn web_page(&self, path: &str, cx: &gpui::App) -> Option<String> {
        super::own_links::server_page(&self.state.read(cx).api_base, self.config.as_ref(), path)
    }

    /// A page the people who run the server in use wrote
    /// (`InstanceConfig::legal_link`); Zrzur's own has its known addresses.
    fn legal(&self, name: &str, cx: &gpui::App) -> Option<String> {
        self.config
            .as_ref()
            .and_then(|c| c.legal_link(name))
            .or_else(|| {
                let own = match name {
                    "terms_of_service" => auth::flows::TERMS,
                    "privacy_policy" => auth::flows::PRIVACY,
                    "guidelines" => auth::flows::GUIDELINES,
                    _ => return None,
                };
                self.other_server(cx).is_none().then(|| own.to_owned())
            })
    }

    /// The page shows the server beside its main button ([`Self::server_line`])
    fn names_server(&self) -> bool {
        match &self.flow {
            Flow::Login => matches!(self.step, Step::Password) && self.qr.is_none() && !self.busy,
            Flow::Create { .. } => true,
            _ => false,
        }
    }

    /// The server in use and "Change", over the main button: quiet for
    /// Zrzur's own, clear for another one.
    fn server_line(&self, p: &Palette, rtl: bool, cx: &mut Context<Self>) -> Div {
        let other = self.other_server(cx);
        let plain = self.state.read(cx).api_base.starts_with("http://");
        let host = other
            .clone()
            .unwrap_or_else(|| zrzur_core::own_server::DEFAULT_NAME.to_owned());
        let shown = format!("\u{2068}{host}\u{2069}");
        let line = zrzur_i18n::t_args(
            "Server: {host}",
            &[("host", zrzur_i18n::Arg::from(shown.as_str()))],
        );
        let (size, weight, color) = if other.is_some() {
            (14., FontWeight::SEMIBOLD, p.fg_primary)
        } else {
            (13., FontWeight::NORMAL, p.fg_muted)
        };
        let change = Self::help_link("auth-server-change", p, t("Change").into_owned()).on_click(
            cx.listener(|this, _, window, cx| {
                if !this.busy {
                    login_server::open(this.state.clone(), cx.entity().downgrade(), window, cx);
                }
            }),
        );
        let words = |s: &str, size: f32, weight, color| {
            div()
                .w_full()
                .text_size(px(size))
                .line_height(px(20.))
                .font_weight(weight)
                .text_color(color)
                .when(rtl, |d| d.text_right())
                .child(crate::ui::dir_text::says(s))
        };
        v_flex()
            .w_full()
            .gap(px(4.))
            .child(
                row(rtl)
                    .w_full()
                    .items_center()
                    .gap(px(12.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(words(&line, size, weight, color)),
                    )
                    .child(change),
            )
            .when(plain, |d| {
                d.child(words(
                    &t("This connection is not encrypted."),
                    13.,
                    FontWeight::MEDIUM,
                    p.warning,
                ))
            })
    }

    /// (secfix) "Connect to another server?": the person agrees once per
    /// server, or goes back to Zrzur's own.
    fn server_prompt(
        &mut self,
        p: &Palette,
        rtl: bool,
        host: &str,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let shown = format!("\u{2068}{host}\u{2069}");
        let body = zrzur_i18n::t_args(
            "Zrzur was started with the server {host}. It is not Zrzur's own server. Continue only if you run this server or trust it: your email, password and messages go there.",
            &[("host", zrzur_i18n::Arg::from(shown.as_str()))],
        );
        let go = self.action_button(
            "auth-server-continue",
            p,
            t("Continue").into_owned(),
            false,
            |this, _, _, cx| {
                let base = this.state.read(cx).api_base.clone();
                crate::session::approve_server(&base);
                this.server_ok = true;
                Self::load_config(this.state.clone(), cx);
                cx.notify();
            },
            cx,
        );
        let home = Self::help_link(
            "auth-server-default",
            p,
            t("Use Zrzur's server").into_owned(),
        )
        .on_click(
            cx.listener(|this, _, window, cx| this.change_server(crate::DEFAULT_API, window, cx)),
        );
        v_flex()
            .w_full()
            .max_w(px(400.))
            .gap(px(28.))
            // (lane polish3) Arabic with the Latin host inside: laid out by
            // `dir_text::says` (BidiText, right-to-left base); the page's
            // own line wrapper shaped the words left to right
            .child(if rtl {
                v_flex()
                    .w_full()
                    .items_end()
                    .child(self.heading(
                        p,
                        rtl,
                        t("Connect to another server?").into_owned(),
                        None,
                        window,
                    ))
                    .child(
                        div()
                            .w_full()
                            .mt(px(8.))
                            .text_size(px(15.))
                            .line_height(px(28.))
                            .text_color(p.fg_secondary)
                            .text_right()
                            .child(crate::ui::dir_text::says(&body)),
                    )
            } else {
                v_flex().w_full().child(self.heading(
                    p,
                    rtl,
                    t("Connect to another server?").into_owned(),
                    Some(body),
                    window,
                ))
            })
            .child(row(rtl).w_full().child(go))
            .child(row(rtl).w_full().justify_center().mt(px(-8.)).child(home))
    }

    fn card(&mut self, p: &Palette, rtl: bool, window: &Window, cx: &mut Context<Self>) -> Div {
        let host = self.other_server(cx);
        if let Some(host) = &host
            && !self.server_ok
        {
            return self.server_prompt(p, rtl, host, window, cx);
        }
        let inner = self.card_inner(p, rtl, window, cx);
        // (secfix) another server than Zrzur's is always named: beside the
        // main button, else above the form
        let Some(host) = host.filter(|_| !self.names_server()) else {
            return inner;
        };
        let shown = format!("\u{2068}{host}\u{2069}");
        let line = zrzur_i18n::t_args(
            "Server: {host}",
            &[("host", zrzur_i18n::Arg::from(shown.as_str()))],
        );
        v_flex()
            .w_full()
            .max_w(px(400.))
            .gap(px(16.))
            .child(
                row(rtl).w_full().child(
                    text(line, 14., 20., FontWeight::MEDIUM, p.fg_secondary)
                        .when(rtl, |d| d.text_right()),
                ),
            )
            .child(inner)
    }

    fn on_submit(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.submit(window, cx);
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // (secfix) nothing goes to another server before the person agreed
        if !self.server_ok {
            return;
        }
        if self.busy {
            return;
        }
        if !matches!(self.flow, Flow::Login) {
            return self.submit_flow(window, cx);
        }
        self.problems.clear();
        let body = match &self.step {
            Step::Password => {
                let email = self.email.read(cx).value().trim().to_owned();
                let password = self.password.read(cx).value().to_string();
                // FlowLogin: nothing is sent while a field is empty
                if email.is_empty() {
                    self.problems
                        .push((Field::Email, t("Please fill in this field.").into_owned()));
                }
                if password.is_empty() {
                    self.problems.push((
                        Field::Password,
                        t("Please fill in this field.").into_owned(),
                    ));
                }
                if !self.problems.is_empty() {
                    cx.notify();
                    return;
                }
                self.passkey_last = false;
                self.passkey_error = None;
                json!({ "email": email, "password": password })
            }
            Step::Mfa {
                ticket, recovery, ..
            } => {
                let code = self.code.read(cx).value().trim().replace(' ', "");
                if code.is_empty() {
                    self.problems
                        .push((Field::Code, t("Please fill in this field.").into_owned()));
                    cx.notify();
                    return;
                }
                let response = if *recovery {
                    json!({ "recovery_code": code })
                } else {
                    json!({ "totp_code": code })
                };
                json!({ "mfa_ticket": ticket, "mfa_response": response })
            }
        };
        self.log_in(body, window, cx);
    }

    /// `POST /auth/session/login` with `body` (credentials, a code, or the
    /// ticket of a verify link), then the next step: the app, the second
    /// step, or why it did not work.
    fn log_in(&mut self, mut body: serde_json::Value, window: &mut Window, cx: &mut Context<Self>) {
        // `sessionName.ts`: "Zrzur for Web (zrzur-desktop on Windows 10)" in
        // the language in use (zrzur_logic::client::session_name)
        body["friendly_name"] = json!(session_name());
        // a sign-in of another kind ends the QR panel and its claims
        // (re-check N1: a passkey finished while the panel was open)
        if self.qr.is_some() {
            self.qr = None;
        }
        self.qr_generation += 1;
        self.busy = true;
        self.error = None;
        cx.notify();
        self.request(
            auth::flows::AuthRequest::Login(body),
            window,
            cx,
            |this, result, _, cx| {
                let result = result.and_then(|v| {
                    serde_json::from_value::<v0::ResponseLogin>(v)
                        .map_err(|e| ApiError::Decode(e.to_string()))
                });
                match result {
                    Ok(v0::ResponseLogin::Success(session)) => {
                        this.state.update(cx, |s, cx| s.signed_in(session, cx));
                    }
                    Ok(v0::ResponseLogin::MFA {
                        ticket,
                        allowed_methods,
                    }) => {
                        let totp = allowed_methods
                            .iter()
                            .any(|m| matches!(m, v0::MFAMethod::Totp));
                        let recovery = allowed_methods
                            .iter()
                            .any(|m| matches!(m, v0::MFAMethod::Recovery));
                        this.flow = Flow::Login;
                        this.step = Step::Mfa {
                            ticket,
                            recovery: !totp,
                            can_switch: totp && recovery,
                        };
                    }
                    Ok(v0::ResponseLogin::Disabled { .. }) => {
                        this.flow = Flow::Restricted(auth::Restriction {
                            kind: "Disabled".into(),
                            ..Default::default()
                        });
                    }
                    Err(e) => {
                        if let Some(r) = auth::restriction_of(&e) {
                            this.step = Step::Password;
                            this.flow = Flow::Restricted(r);
                        } else if let Flow::Verify { state, .. } = &mut this.flow {
                            // the account is verified either way: say what went
                            // wrong and offer the normal login (the ticket is used)
                            *state = auth::Verify::Success {
                                ticket: None,
                                login_error: Some(login_error(&e)),
                            };
                        } else if auth::error_kind(&e).as_deref() == Some("CaptchaFailed")
                            && this.captcha
                        {
                            // the captcha the server now asks for is a web widget
                            if let Some(page) = this.web_page("/login", cx) {
                                cx.open_url(&page);
                            }
                            this.error = Some(login_error(&e));
                        } else {
                            this.error = Some(login_error(&e));
                        }
                        // (lane passkey) a passkey sign-in says why under the form
                        if this.passkey_last && this.error.is_some() {
                            this.passkey_error = this.error.take();
                        }
                    }
                }
            },
        );
    }

    fn toggle_recovery(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        if let Step::Mfa { recovery, .. } = &mut self.step {
            *recovery = !*recovery;
            let placeholder = if *recovery { "" } else { "000000" };
            self.code.update(cx, |s, cx| {
                s.set_placeholder(placeholder, window, cx);
                s.set_value("", window, cx);
            });
        }
        self.problems.clear();
        self.error = None;
        cx.notify();
    }

    fn back(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.step = Step::Password;
        self.error = None;
        self.problems.clear();
        self.code.update(cx, |s, cx| s.set_value("", window, cx));
        cx.notify();
    }
}

fn login_error(e: &ApiError) -> String {
    crate::errors::error_text(e)
}

fn session_name() -> String {
    use zrzur_logic::client::session_name::{
        DESKTOP_DEVICE, FRIENDLY_NAME, FRIENDLY_NAME_UNKNOWN, desktop_os_name,
    };
    match desktop_os_name(std::env::consts::OS) {
        Some(os) => zrzur_i18n::t_args(
            FRIENDLY_NAME,
            &[("name", DESKTOP_DEVICE.into()), ("os", os.into())],
        ),
        None => zrzur_i18n::t(FRIENDLY_NAME_UNKNOWN).into_owned(),
    }
}

fn open(url: &'static str) -> impl Fn(&ClickEvent, &mut Window, &mut gpui::App) + 'static {
    move |_, _, cx| cx.open_url(url)
}

/// A row that runs from the inline start (mirrored in Arabic).
fn row(_rtl: bool) -> Div {
    crate::ui::kit::hrow()
}

/// gpui shapes every line left to right: in Arabic the neutrals at a
/// line's ends (a final "." or "،", "؟") would land on the wrong side.
/// Between two RIGHT-TO-LEFT MARKs they take the line's own direction (as
/// `bidi_text.rs` does).
fn directed(s: &str) -> String {
    if super::is_rtl()
        && s.chars()
            .any(|c| matches!(c, '\u{0590}'..='\u{08FF}' | '\u{FB1D}'..='\u{FEFF}'))
    {
        format!("\u{200F}{s}\u{200F}")
    } else {
        s.to_owned()
    }
}

/// Text at a fixed size and line height.
fn text(s: impl Into<SharedString>, size: f32, line: f32, weight: FontWeight, color: Hsla) -> Div {
    let s: SharedString = s.into();
    div()
        .text_size(px(size))
        .line_height(px(line))
        .font_weight(weight)
        .text_color(color)
        .child(directed(&s))
}

fn picture(image: Arc<Image>, size: f32) -> impl IntoElement + use<> {
    img(image).size(px(size)).flex_none()
}

/// The shaped width of `s` (joined Arabic letters are narrower than the
/// per-letter widths gpui's line wrapper adds up, so lines are measured
/// shaped, as a browser does).
fn measure(window: &Window, font: &gpui::Font, size: f32, s: &str) -> f32 {
    let run = gpui::TextRun {
        len: s.len(),
        font: font.clone(),
        color: gpui::black(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    window
        .text_system()
        .shape_line(SharedString::from(s.to_owned()), px(size), &[run], None)
        .width
        .into()
}

/// `text` broken into lines no wider than `width`, in reading order: at
/// spaces, or between characters for a word (or a script without spaces)
/// that does not fit.
fn wrap(window: &Window, size: f32, weight: FontWeight, text: &str, width: f32) -> Vec<String> {
    let mut font = gpui::font(window.text_style().font_family.clone());
    font.weight = weight;
    let mut lines = Vec::new();
    let mut current = String::new();
    for word in text.split(' ') {
        let candidate = if current.is_empty() {
            word.to_owned()
        } else {
            format!("{current} {word}")
        };
        if measure(window, &font, size, &candidate) <= width {
            current = candidate;
            continue;
        }
        if !current.is_empty() {
            lines.push(std::mem::take(&mut current));
        }
        // a word wider than the line: break it between characters
        for ch in word.chars() {
            let candidate = format!("{current}{ch}");
            if !current.is_empty() && measure(window, &font, size, &candidate) > width {
                lines.push(std::mem::take(&mut current));
                current.push(ch);
            } else {
                current = candidate;
            }
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    lines
}

/// The narrowest width that keeps `text` on as few lines as at `max`
/// (CSS `text-wrap: balance`).
fn balanced_width(window: &Window, text: &str, size: f32, weight: FontWeight, max: f32) -> f32 {
    let target = wrap(window, size, weight, text, max).len();
    if target <= 1 {
        return max;
    }
    let (mut lo, mut hi) = (max / target as f32, max);
    while hi - lo > 1. {
        let mid = (lo + hi) / 2.;
        if wrap(window, size, weight, text, mid).len() > target {
            lo = mid
        } else {
            hi = mid
        }
    }
    hi.ceil() + 1.
}

/// A wrapped paragraph drawn line by line. gpui wraps a right-to-left
/// paragraph from its visual left end, so Arabic lines came out in the
/// wrong order; broken here in reading order, each line is its own run.
fn paragraph(
    s: &str,
    size: f32,
    line: f32,
    weight: FontWeight,
    color: Hsla,
    width: f32,
    align: TextAlign,
    window: &Window,
) -> Div {
    let lines = wrap(window, size, weight, s, width);
    v_flex()
        .text_size(px(size))
        .line_height(px(line))
        .font_weight(weight)
        .text_color(color)
        .map(|d| match align {
            TextAlign::Center => d.items_center(),
            TextAlign::Right => d.items_end(),
            TextAlign::Left => d.items_start(),
        })
        .children(
            lines
                .into_iter()
                .map(|l| div().whitespace_nowrap().child(directed(&l))),
        )
}

impl LoginView {
    fn focused(&self, input: &Entity<InputState>, window: &Window, cx: &gpui::App) -> bool {
        input
            .read(cx)
            .presentation()
            .focus_handle()
            .is_focused(window)
    }

    /// The message under a field, if its value has a problem.
    fn problem(&self, field: Field) -> Option<String> {
        self.problems
            .iter()
            .find(|(f, _)| *f == field)
            .map(|(_, m)| m.clone())
    }

    /// A field as the auth card draws it: label above (13/20, 600), a
    /// 48 px box with a hairline, radius 12, a raspberry ring on focus.
    fn field(
        &mut self,
        id: &'static str,
        p: &Palette,
        rtl: bool,
        label: String,
        aside: Option<AnyElement>,
        input: &Entity<InputState>,
        suffix: Option<AnyElement>,
        problem: Option<String>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let focused = self.focused(input, window, cx);
        let label_row = row(rtl)
            .justify_between()
            .items_center()
            .gap_2()
            .child(text(label, 13., 20., FontWeight::SEMIBOLD, p.fg_secondary))
            .children(aside);
        let input_el = Input::new(input)
            .appearance(false)
            .flex_1()
            .h(px(48.))
            .px_0()
            .py_0()
            .text_size(px(15.))
            .line_height(px(22.))
            .text_color(p.fg_primary);
        let frame = div()
            .id(id)
            .flex()
            .when(rtl, |d| d.flex_row_reverse())
            .items_center()
            .w_full()
            .h(px(50.))
            .px(px(14.))
            .rounded(px(12.))
            .bg(p.field)
            .border_1()
            .border_color(if focused { p.accent } else { hairline(p, 0.10) })
            .when(focused, |d| {
                d.shadow(vec![gpui::BoxShadow {
                    color: p.accent.opacity(0.22),
                    offset: gpui::point(px(0.), px(0.)),
                    blur_radius: px(0.),
                    spread_radius: px(4.),
                    inset: false,
                }])
            })
            .child(input_el)
            .children(suffix);
        let alert = problem.map(|message| {
            let icon = self.art.icon("warning-circle", 14., p.error, 0., 0.);
            // `authHintIn 160ms` standard (lane motion)
            let id = gpui::ElementId::Name(format!("auth-hint:{message}").into());
            let hint = row(rtl)
                .gap(px(6.))
                .items_center()
                .child(picture(icon, 14.))
                .child(text(message, 13., 18., FontWeight::MEDIUM, p.error));
            crate::ui::kit::presence::rise_in(hint, id, 160)
        });
        v_flex()
            .w_full()
            .gap(px(8.))
            .child(label_row)
            .child(frame)
            .children(alert)
    }

    /// The primary action: 48 px, radius 12, 15 px bold, a light on its
    /// top edge and the accent's glow under it.
    fn primary_button(
        &mut self,
        p: &Palette,
        label: String,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let busy = self.busy;
        self.action_button("auth-submit", p, label, busy, Self::on_submit, cx)
    }

    /// `AuthButton`: 48 px, radius 12, 15 px bold, a light on its top edge
    /// and the accent's glow under it; a spinner while `busy`.
    fn action_button(
        &mut self,
        id: &'static str,
        p: &Palette,
        label: String,
        busy: bool,
        on_click: impl Fn(&mut Self, &ClickEvent, &mut Window, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .id(id)
            .relative()
            .flex()
            .flex_1()
            .min_w_0()
            .h(px(48.))
            .items_center()
            .justify_center()
            .gap_2()
            .rounded(px(12.))
            // (lane kit, review item 4) the Filled look: theme fill, press, focus ring
            .map(crate::ui::kit::button::filled_look)
            .cursor_pointer()
            // gpui's blur radius is the standard deviation: half the CSS blur
            .shadow(vec![
                gpui::BoxShadow {
                    color: gpui::white().opacity(0.18),
                    offset: gpui::point(px(0.), px(1.)),
                    blur_radius: px(0.),
                    spread_radius: px(0.),
                    inset: true,
                },
                gpui::BoxShadow {
                    color: p.accent.opacity(0.8),
                    offset: gpui::point(px(0.), px(8.)),
                    blur_radius: px(12.),
                    spread_radius: px(-12.),
                    inset: false,
                },
            ])
            .when(busy, |d| {
                d.child(
                    gpui_component::spinner::Spinner::new()
                        .color(crate::ui::frame::tok::current().on_accent)
                        .with_size(px(16.)),
                )
            })
            .child(text(
                label,
                15.,
                20.,
                FontWeight::BOLD,
                crate::ui::frame::tok::current().on_accent,
            ))
            .on_click(cx.listener(move |this, ev, window, cx| {
                if !this.busy {
                    on_click(this, ev, window, cx)
                }
            }))
            .into_any_element()
    }

    /// A small link of the flows (13/20, 500, the brand's link colour).
    fn help_link(id: &'static str, p: &Palette, label: String) -> Stateful<Div> {
        div()
            .id(id)
            .flex()
            .items_center()
            .min_h(px(24.))
            .flex_none()
            .text_size(px(13.))
            .line_height(px(20.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(p.accent_text)
            .cursor_pointer()
            .hover(|s| s.underline())
            .child(label)
    }

    fn heading(
        &self,
        p: &Palette,
        ar: bool,
        title: String,
        subtitle: Option<String>,
        window: &Window,
    ) -> impl IntoElement + use<> {
        let align = if ar {
            TextAlign::Right
        } else {
            TextAlign::Left
        };
        v_flex()
            .w_full()
            .when(ar, |d| d.items_end())
            .child(paragraph(
                &title,
                28.,
                if ar { 44. } else { 36. },
                FontWeight::BOLD,
                p.header_primary,
                400.,
                align,
                window,
            ))
            .children(subtitle.map(|s| {
                paragraph(
                    &s,
                    15.,
                    if ar { 28. } else { 24. },
                    FontWeight::NORMAL,
                    p.fg_secondary,
                    400.,
                    align,
                    window,
                )
                .mt(px(8.))
            }))
    }

    fn error_box(&mut self, p: &Palette, rtl: bool) -> Option<impl IntoElement + use<>> {
        let e = self.error.clone()?;
        let icon = self.art.icon("warning-circle", 16., p.error, 0., 0.);
        // `authHintIn 160ms` standard (lane motion)
        let id = gpui::ElementId::Name(format!("auth-error:{e}").into());
        Some(crate::ui::kit::presence::rise_in(
            row(rtl)
                .items_start()
                .gap(px(10.))
                .px(px(16.))
                .py(px(12.))
                .rounded(px(12.))
                .bg(gpui::rgba(0xda373c29))
                .border_1()
                .border_color(p.error.opacity(0.45))
                .child(div().mt(px(2.)).child(picture(icon, 16.)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(14.))
                        .line_height(px(if rtl { 22. } else { 20. }))
                        .text_color(p.fg_primary)
                        .when(rtl, |d| d.text_right())
                        .child(e),
                ),
            id,
            160,
        ))
    }

    fn card_inner(
        &mut self,
        p: &Palette,
        rtl: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let ar = rtl;
        let mut card = v_flex().w_full().max_w(px(400.)).gap(px(28.));
        // (G-194, G-195) a step after signing in takes the page (the web's
        // FlowLogin `Match`es on the lifecycle state)
        if let Some(step) = self.state.read(cx).signin.step().cloned() {
            return self.step_card(step, p, rtl, window, cx);
        }
        if !matches!(self.flow, Flow::Login) {
            return self.flow_card(p, rtl, window, cx);
        }
        // (lane qr) the phone panel takes the form's place
        if self.qr.is_some() && matches!(self.step, Step::Password) {
            return self.qr_card(p, rtl, window, cx);
        }
        if self.busy && matches!(self.step, Step::Password) {
            // the web's "Logging you in…" step: the title and the working button
            let button = self.primary_button(p, t("Log in").into_owned(), cx);
            return card
                .child(self.heading(p, ar, t("Logging you in…").into_owned(), None, window))
                .child(row(rtl).w_full().mt(px(8.)).child(button));
        }
        match &self.step {
            Step::Password => {
                // a server without e-mail can send neither link
                let forgot = self.email_on.then(|| {
                    Self::help_link("auth-forgot", p, t("Forgot password?").into_owned())
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.navigate(Route::Reset, window, cx)
                        }))
                        .into_any_element()
                });
                let email = self.email.clone();
                let email_field = self.field(
                    "auth-email",
                    p,
                    rtl,
                    t("Email").into_owned(),
                    None,
                    &email,
                    None,
                    self.problem(Field::Email),
                    window,
                    cx,
                );
                let password_field = self.password_field(
                    "auth-password",
                    p,
                    rtl,
                    Field::Password,
                    forgot,
                    window,
                    cx,
                );
                let help = row(rtl)
                    .w_full()
                    .justify_between()
                    .mt(px(-8.))
                    .when(self.email_on, |d| {
                        d.child(
                            Self::help_link(
                                "auth-resend",
                                p,
                                t("Resend verification").into_owned(),
                            )
                            .on_click(cx.listener(
                                |this, _, window, cx| this.navigate(Route::Resend, window, cx),
                            )),
                        )
                    })
                    // (lane passkey) only where passkeys work, as the web's `passkeysSupported()`
                    .when(self.passkey_app.is_some(), |d| {
                        d.child(
                            Self::help_link(
                                "auth-passkey",
                                p,
                                t("Sign in with a passkey").into_owned(),
                            )
                            .on_click(cx.listener(
                                |this, _, window, cx| this.passkey_sign_in(false, window, cx),
                            )),
                        )
                    });
                // the web's `<FlowText role="alert">` under the form
                let passkey_error = self.passkey_error.clone().map(|e| {
                    let align = if ar {
                        TextAlign::Right
                    } else {
                        TextAlign::Left
                    };
                    paragraph(
                        &e,
                        15.,
                        if ar { 26. } else { 24. },
                        FontWeight::NORMAL,
                        p.fg_secondary,
                        400.,
                        align,
                        window,
                    )
                });
                let error = self.error_box(p, rtl);
                let server = self.server_line(p, rtl, cx);
                let button = self.primary_button(p, t("Log in").into_owned(), cx);
                card = card
                    .child(self.heading(
                        p,
                        ar,
                        t("Welcome back").into_owned(),
                        Some(t("Log in to pick up right where you left off.").into_owned()),
                        window,
                    ))
                    .child(
                        v_flex()
                            .w_full()
                            .gap(px(20.))
                            .child(email_field)
                            .child(password_field)
                            .child(help)
                            .children(error)
                            .child(server)
                            .child(row(rtl).w_full().child(button))
                            // (lane qr) the phone approves it, no password typed here
                            .children(self.qr_offered(cx).then(|| self.qr_button(p, cx))),
                    )
                    .children(passkey_error)
                    .children(self.back_to_accounts(p, rtl, cx))
                    .child(self.account_switch(p, rtl, false, cx));
            }
            Step::Mfa {
                recovery,
                can_switch,
                ..
            } => {
                let (recovery, can_switch) = (*recovery, *can_switch);
                let code = self.code.clone();
                let code_field = self.field(
                    "auth-code",
                    p,
                    rtl,
                    if recovery {
                        t("Recovery code")
                    } else {
                        t("Code from your authenticator app")
                    }
                    .into_owned(),
                    None,
                    &code,
                    None,
                    self.problem(Field::Code),
                    window,
                    cx,
                );
                let arrow = self.art.icon(
                    if rtl { "arrow-right" } else { "arrow-left" },
                    18.,
                    p.fg_secondary,
                    0.,
                    0.,
                );
                let back = row(rtl)
                    .id("auth-back")
                    .role(gpui::Role::Button)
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
                    .child(text(
                        t("Back").into_owned(),
                        15.,
                        22.,
                        FontWeight::MEDIUM,
                        p.fg_secondary,
                    ))
                    .on_click(cx.listener(Self::back));
                let error = self.error_box(p, rtl);
                let button = self.primary_button(p, t("Confirm").into_owned(), cx);
                card = card
                    .child(
                        self.heading(
                            p,
                            ar,
                            t("Confirm it's you").into_owned(),
                            Some(
                                if recovery {
                                    t("Enter one of the recovery codes you saved.")
                                } else {
                                    t("Enter the 6-digit code from your authenticator app.")
                                }
                                .into_owned(),
                            ),
                            window,
                        ),
                    )
                    .child(
                        v_flex()
                            .w_full()
                            .gap(px(20.))
                            .child(code_field)
                            .children(error)
                            .child(
                                row(rtl)
                                    .w_full()
                                    .mt(px(8.))
                                    .gap(px(12.))
                                    .child(back)
                                    .child(button),
                            ),
                    )
                    .when(can_switch, |c| {
                        c.child(
                            crate::ui::kit::hrow()
                                .w_full()
                                .justify_center()
                                .mt(px(-8.))
                                .child(
                                    div()
                                        .id("auth-switch-method")
                                        .flex()
                                        .items_center()
                                        .min_h(px(36.))
                                        .px(px(4.))
                                        .text_size(px(15.))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(p.accent_text)
                                        .cursor_pointer()
                                        .hover(|s| s.underline())
                                        .child(
                                            if recovery {
                                                t("Use your authenticator app")
                                            } else {
                                                t("Use a recovery code instead")
                                            }
                                            .into_owned(),
                                        )
                                        .on_click(cx.listener(Self::toggle_recovery)),
                                ),
                        )
                    });
            }
        }
        card
    }

    /// "New to Zrzur? Create account →" under the login form, "Already
    /// have an account? Log in →" under the sign-up form.
    /// (lane accounts) FlowLogin's `FlowLinks` "Accounts on this device":
    /// adding an account, the ones already signed in here stay a tap away
    /// ("Back to {name}", the web's `returnToAccount`).
    fn back_to_accounts(&mut self, p: &Palette, rtl: bool, cx: &mut Context<Self>) -> Option<Div> {
        let accounts = self.state.read(cx).accounts.ordered();
        if accounts.is_empty() {
            return None;
        }
        let mut links = row(rtl)
            .w_full()
            .flex_wrap()
            .justify_center()
            .gap_x(px(24.))
            .gap_y(px(4.))
            .mt(px(-8.));
        for (i, account) in accounts.into_iter().enumerate() {
            let name = [&account.name, &account.username]
                .into_iter()
                .find(|n| !n.is_empty())
                .cloned()
                .unwrap_or_else(|| "…".into());
            let label = zrzur_i18n::t_args(
                "Back to {name}",
                &[(
                    "name",
                    zrzur_i18n::Arg::from(format!("\u{2068}{name}\u{2069}").as_str()),
                )],
            );
            let user = account.key().to_owned();
            links = links.child(
                div()
                    .id(("return-to-account", i))
                    .flex()
                    .items_center()
                    .min_h(px(36.))
                    .px(px(4.))
                    .rounded(px(4.))
                    .text_size(px(15.))
                    .line_height(px(22.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(p.accent_text)
                    .cursor_pointer()
                    .hover(|s| s.underline())
                    .child(label)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let user = user.clone();
                        this.state
                            .update(cx, |s, cx| s.return_to_account(&user, cx));
                    })),
            );
        }
        Some(links)
    }

    fn account_switch(
        &mut self,
        p: &Palette,
        rtl: bool,
        create: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let arrow = self.art.icon(
            if rtl { "arrow-left" } else { "arrow-right" },
            16.,
            p.accent_text,
            0.,
            0.,
        );
        let (question, link, to) = if create {
            (t("Already have an account?"), t("Log in"), Route::Login)
        } else {
            (
                t("New to Zrzur?"),
                t("Create account"),
                Route::Create { code: None },
            )
        };
        row(rtl)
            .w_full()
            .justify_center()
            .items_center()
            .flex_wrap()
            .gap(px(8.))
            .pt(px(20.))
            .border_t_1()
            .border_color(hairline(p, 0.08))
            .child(text(
                question.into_owned(),
                14.,
                20.,
                FontWeight::NORMAL,
                p.fg_secondary,
            ))
            .child(
                row(rtl)
                    .id("auth-switch")
                    .items_center()
                    .gap(px(4.))
                    .min_h(px(24.))
                    .text_size(px(14.))
                    .line_height(px(20.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.accent_text)
                    .cursor_pointer()
                    .hover(|s| s.underline())
                    .child(link.into_owned())
                    .child(picture(arrow, 16.))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.navigate(to.clone(), window, cx)
                    })),
            )
    }

    fn top_bar(
        &mut self,
        p: &Palette,
        rtl: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        // Maher 2026-12-15: the title bar already shows the logo right above; the brand row keeps the word only
        let _ = &self.art;
        let globe = self.art.icon("globe", 16., p.fg_primary, 0., 0.);
        let current = zrzur_i18n::locale();
        let state = self.state.clone();
        // (lane controls) the app's one select with this pill as its trigger
        let language = {
            let p = *p;
            let border = hairline(&p, 0.10);
            let options = Locale::ALL
                .iter()
                .map(|&l| crate::ui::kit::SelectOption::new(l.code(), l.native_name()))
                .collect();
            crate::ui::kit::Select::new("auth-language", Some(current.code()), options)
                .width(148.)
                .menu_min_w(180.)
                .on_change(move |code, _, cx| {
                    if let Some(l) = Locale::ALL.iter().copied().find(|l| l.code() == &*code) {
                        state.update(cx, |s, cx| s.set_language(l, cx));
                    }
                })
                .trigger(move |ts, _, _| {
                    let ring = ts.focused || ts.open > 0.5;
                    row(rtl)
                        .w(px(148.))
                        .h(px(36.))
                        .rounded(px(999.))
                        .border_1()
                        .border_color(if ring { p.accent } else { border })
                        .items_center()
                        .when(rtl, |d| d.pr(px(11.)).pl(px(9.)))
                        .when(!rtl, |d| d.pl(px(11.)).pr(px(9.)))
                        .child(picture(globe.clone(), 16.))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .mx(px(9.))
                                .overflow_hidden()
                                .text_ellipsis()
                                .whitespace_nowrap()
                                .when(rtl, |d| d.text_right())
                                .child(text(
                                    ts.label,
                                    13.,
                                    19.5,
                                    FontWeight::SEMIBOLD,
                                    p.fg_secondary,
                                )),
                        )
                        .child(crate::ui::kit::select::chevron(
                            ts.open,
                            16.,
                            quiet_icon(&p),
                        ))
                        .into_any_element()
                })
        };
        let brand = row(rtl).items_center().gap(px(10.)).min_w_0().child(
            text(
                t("Zrzur").into_owned(),
                22.,
                30.,
                FontWeight::BOLD,
                p.header_primary,
            )
            .whitespace_nowrap(),
        );
        let _ = cx;
        row(rtl)
            .w_full()
            .min_h(px(48.))
            .items_center()
            .justify_between()
            .gap(px(12.))
            .child(brand)
            // Maher 2026-12-18: no theme button on the sign-in pages
            .child(row(rtl).items_center().gap(px(8.)).child(language))
    }

    fn footer(&mut self, p: &Palette, rtl: bool, cx: &gpui::App) -> impl IntoElement + use<> {
        let github = self.art.github(18., p.fg_muted);
        let terms = self.legal("terms_of_service", cx);
        let privacy = self.legal("privacy_policy", cx);
        let link = |id: &'static str, label: String, url: String| {
            div()
                .id(id)
                .flex()
                .items_center()
                .min_h(px(24.))
                .cursor_pointer()
                .hover(|s| s.text_color(p.fg_primary))
                .child(label)
                .on_click(move |_, _, cx| cx.open_url(&url))
        };
        row(rtl)
            .w_full()
            .min_h(px(44.))
            .items_center()
            .justify_between()
            .flex_wrap()
            .text_size(px(13.))
            .line_height(px(20.))
            .text_color(p.fg_muted)
            .child(
                row(rtl)
                    .items_center()
                    .flex_wrap()
                    .gap(px(16.))
                    .children(terms.map(|url| link("auth-terms", t("Terms").into_owned(), url)))
                    .children(
                        privacy.map(|url| link("auth-privacy", t("Privacy").into_owned(), url)),
                    )
                    // the guide to the app, whatever the server
                    .child(link(
                        "auth-help",
                        t("Help").into_owned(),
                        "https://zrzur.com/guide".to_owned(),
                    )),
            )
            .child(
                div()
                    .id("auth-github")
                    .role(gpui::Role::Link)
                    .aria_label(t("Source code").into_owned())
                    .flex()
                    .items_center()
                    .min_h(px(24.))
                    .cursor_pointer()
                    .child(picture(github, 18.))
                    .on_click(open(SOURCE_CODE_URL)),
            )
    }

    /// The panel at the end side of wide windows: the scattered icons in the
    /// accent, the big mark with its glow, the headline and the line under it.
    fn showcase(
        &mut self,
        p: &Palette,
        rtl: bool,
        short: bool,
        page_w: f32,
        panel_w: f32,
        window: &Window,
    ) -> impl IntoElement + use<> {
        let accent = p.accent;
        let bg = p.bg_app;
        let icons: Vec<_> = self
            .cells
            .iter()
            .map(|c| (c.icon, c.x, c.y, c.size, c.turn, c.strength))
            .collect::<Vec<_>>()
            .into_iter()
            .map(|(icon, x, y, size, turn, strength)| {
                // a turned icon needs room: the picture is 1.5 × the icon
                let image = self
                    .art
                    .icon(icon, size, mix(accent, bg, strength), turn, 6.);
                let full = size * 1.5;
                let d = div().absolute().top(relative(y / 100.)).mt(px(-full / 2.));
                let d = if rtl {
                    // inset-inline-start is the right edge; the -50 % shift
                    // still moves the icon to the left
                    d.right(relative(x / 100.))
                        .mr(px(size / 2. - (full - size) / 2.))
                } else {
                    d.left(relative(x / 100.)).ml(px(-full / 2.))
                };
                d.child(picture(image, full))
            })
            .collect();
        // the mark: clamp(180px, 28%, 300px), or clamp(140px, 22%, 220px)
        // in windows up to 820 px tall, of the panel's content width
        let pad_x = (page_w * 0.05).clamp(40., 80.);
        let content_w = panel_w - 2. * pad_x;
        let mark_w = if short {
            (content_w * 0.22).clamp(140., 220.)
        } else {
            (content_w * 0.28).clamp(180., 300.)
        };
        let mark_h = mark_w * 112. / 216.;
        let mark = self.art.showcase_mark(mark_w, accent);
        let heading_size = (page_w * 0.024).clamp(28., 36.);
        let headline = t("Talk, play and meet up, all in one place").into_owned();
        // the web sets -0.01em letter spacing, which gpui cannot: break the
        // lines where the web does, with room for the tighter letters
        let spacing = 0.01 * heading_size * headline.chars().count() as f32;
        let heading_w = balanced_width(
            window,
            &headline,
            heading_size,
            FontWeight::BOLD,
            content_w.min(580.) + spacing,
        );
        let ar = rtl;
        div()
            .relative()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .h_full()
            .items_center()
            .justify_center()
            .overflow_hidden()
            .rounded(px(28.))
            .bg(bg)
            .border_1()
            .border_color(gpui::white().opacity(0.06))
            .px(px(pad_x))
            .py(px(56.))
            .text_color(p.fg_primary)
            .child(div().absolute().inset_0().children(icons))
            .child(
                div()
                    .relative()
                    .flex_none()
                    .w(px(mark_w))
                    .h(px(mark_h))
                    .mb(px(if short { 20. } else { 28. }))
                    .child(
                        img(mark)
                            .absolute()
                            .left(px(-SHOWCASE_GLOW))
                            .top(px(-SHOWCASE_GLOW))
                            .w(px(mark_w + 2. * SHOWCASE_GLOW))
                            .h(px(mark_h + 2. * SHOWCASE_GLOW)),
                    ),
            )
            .child(
                div().flex_none().w(px(heading_w)).flex().justify_center().child(paragraph(
                    &headline,
                    heading_size,
                    if ar { heading_size * 1.45 } else { heading_size * 1.15 },
                    FontWeight::BOLD,
                    gpui::rgb(0xF4F4FB).into(),
                    heading_w,
                    TextAlign::Center,
                    window,
                )),
            )
            .child(div().mt(px(14.)).child(paragraph(
                &t("Text and voice channels, events and tournaments for your friends and communities, in your own language.")
                    .into_owned(),
                16.,
                if ar { 30. } else { 26. },
                FontWeight::NORMAL,
                gpui::rgba(0xececf8bd).into(),
                440_f32.min(content_w),
                TextAlign::Center,
                window,
            )))
    }
}

impl Render for LoginView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // a link's token goes to the server in use, once it is agreed to
        if self.server_ok
            && let Some(route) = auth::take_pending()
        {
            self.navigate(route, window, cx);
        }
        let p = colors(cx);
        let rtl = super::is_rtl();
        let viewport = window.viewport_size();
        let (page_w, page_h): (f32, f32) = (viewport.width.into(), viewport.height.into());
        if matches!(self.flow, Flow::Invite { .. }) {
            return self.invite_page(&p, rtl, window, cx).into_any_element();
        }
        let wide = page_w >= 1024.;
        // windows up to 820 px tall: the web's tighter spacing
        let short = page_h <= 820.;
        let form_w = if wide {
            (page_w * 5. / 11.).max(460.)
        } else {
            page_w
        };

        let top = self.top_bar(&p, rtl, cx);
        let card = self.card(&p, rtl, window, cx);
        let footer = self.footer(&p, rtl, cx);
        let form = v_flex()
            .w(px(form_w))
            .flex_none()
            .h_full()
            .px(px(32.))
            .py(px(if short { 12. } else { 20. }))
            .child(top)
            .child(
                div()
                    .id("auth-form-area")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(
                        crate::ui::kit::hrow()
                            .min_h_full()
                            .w_full()
                            .items_center()
                            .justify_center()
                            .py(px(if short { 12. } else { 40. }))
                            // `authCardIn 360ms` standard: each flow page rises 12 px
                            // and fades in (the web's scale .985 waits for K29; lane motion)
                            .child(crate::ui::kit::presence::css_once(
                                card,
                                gpui::ElementId::Name(
                                    format!("auth-card:{:?}", std::mem::discriminant(&self.flow))
                                        .into(),
                                ),
                                360,
                                crate::ui::kit::presence::Curve::Standard,
                                |d, t| {
                                    d.opacity(t.clamp(0., 1.))
                                        .relative()
                                        .top(px(12. * (1. - t)))
                                },
                            )),
                    ),
            )
            .child(footer);

        let showcase = wide.then(|| {
            let panel_w = page_w - form_w - 12.;
            let panel = self.showcase(&p, rtl, short, page_w, panel_w, window);
            div()
                .flex()
                .flex_1()
                .min_w_0()
                .h_full()
                .py(px(12.))
                .when(rtl, |d| d.pl(px(12.)))
                .when(!rtl, |d| d.pr(px(12.)))
                .child(panel)
        });

        row(rtl)
            .size_full()
            .items_start()
            .bg(p.bg_app)
            .text_color(p.fg_primary)
            .child(form)
            .children(showcase)
            .into_any_element()
    }
}

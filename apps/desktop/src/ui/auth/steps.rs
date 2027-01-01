//! (G-194, G-195) The steps after signing in, as `flows/FlowLogin.tsx`
//! shows them in place of the login form while the lifecycle is in
//! `LoggingIn`, `Onboarding` or `AgeRequired` (state in `signin.rs`):
//!
//! - "Logging you in…" while `/onboard/hello` is asked;
//! - "Choose a username" for a new account (`POST /onboard/complete`);
//! - "Add your month and year of birth" when the server asks for it
//!   (`PATCH /auth/account/age`), with "The date you entered is under 16"
//!   once more before an under-16 answer is sent;
//! - "Sorry, we can't create your account" after the server refused it;
//! - "Something went wrong" when the server never answered.

use chrono::Datelike as _;
use gpui::{
    AppContext as _, Context, Div, Entity, FontWeight, ParentElement, Styled, Subscription, Window,
    prelude::*, px,
};
use gpui_component::input::{InputEvent, InputState};
use gpui_component::v_flex;
use serde_json::json;
use zrzur_core::ApiError;
use zrzur_i18n::t;
use zrzur_logic::client::age;

use super::super::{LoginView, login_error, text};
use crate::runtime::run;
use crate::signin::{Event, Step};
use crate::theme::Palette;
use crate::ui::settings::birth_month::{BirthMonthField, to_birth_month};

/// `maxLength` of the web's username field (the server's rule)
const USERNAME_MAX: usize = 32;

/// Development: the under-16 question shown with this answer (`signin-step
/// age-confirm`), for screenshots
#[cfg(debug_assertions)]
pub static PREVIEW_CONFIRM: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// The fields of the steps, made with the page
pub(in crate::ui) fn inputs(
    window: &mut Window,
    cx: &mut Context<LoginView>,
) -> (
    Entity<InputState>,
    Entity<BirthMonthField>,
    Vec<Subscription>,
) {
    let username =
        cx.new(|cx| InputState::new(window, cx).placeholder(t("Your username").into_owned()));
    let birth = cx.new(|cx| BirthMonthField::new(0, 0, window, cx));
    let subs = vec![
        cx.subscribe_in(
            &username,
            window,
            |this: &mut LoginView, input, ev: &InputEvent, window, cx| match ev {
                InputEvent::PressEnter { .. } => this.choose_username(window, cx),
                InputEvent::Change => {
                    // maxlength 32
                    let value = input.read(cx).value().to_string();
                    if value.chars().count() > USERNAME_MAX {
                        let cut: String = value.chars().take(USERNAME_MAX).collect();
                        input.update(cx, |s, cx| s.set_value(cut, window, cx));
                    }
                    this.error = None;
                    cx.notify();
                }
                InputEvent::Focus | InputEvent::Blur => cx.notify(),
            },
        ),
        cx.observe(&birth, |this: &mut LoginView, _, cx| {
            this.error = None;
            cx.notify();
        }),
    ];
    (username, birth, subs)
}

impl LoginView {
    fn signin_event(&mut self, event: Event, cx: &mut Context<Self>) {
        self.state.update(cx, |s, cx| s.signin_event(event, cx));
    }

    /// `select`: `POST /onboard/complete` with the chosen name, then the app
    fn choose_username(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy || self.state.read(cx).signin.step() != Some(&Step::Onboarding) {
            return;
        }
        let name = self.username.read(cx).value().trim().to_owned();
        let problem = if name.is_empty() {
            Some(t("Please fill in this field.").into_owned())
        } else {
            crate::ui::modals::switcher::username_problem(&name)
        };
        if let Some(problem) = problem {
            self.error = Some(problem);
            cx.notify();
            return;
        }
        let Some(api) = self.state.read(cx).core.api() else {
            return;
        };
        self.busy = true;
        self.error = None;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let result = match run(async move { api.onboard_complete(&name).await }).await {
                Ok(r) => r,
                Err(e) => Err(ApiError::Network(e.to_string())),
            };
            let _ = this.update_in(cx, |this, _, cx| {
                this.busy = false;
                match result {
                    Ok(user) => {
                        this.state.update(cx, |s, _| s.store.upsert_user(user));
                        this.signin_event(Event::UserCreated, cx);
                    }
                    Err(e) => this.error = Some(login_error(&e)),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// `declare`: the month and year of birth; below 16 asked once more
    /// (`confirmed` is that answer), then `PATCH /auth/account/age`
    fn declare_age(
        &mut self,
        confirmed: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy || self.state.read(cx).signin.step() != Some(&Step::AgeRequired) {
            return;
        }
        let value = match confirmed {
            Some(v) => v,
            None => {
                let field = self.birth.read(cx);
                let (month, year) = field.value(cx);
                if month == 0 || year == 0 || field.problem(cx).is_some() {
                    self.error = Some(t("Please fill in this field.").into_owned());
                    cx.notify();
                    return;
                }
                let value = to_birth_month(year, month);
                // below 16: ask once more, so a slip of the finger doesn't end it
                let now = chrono::Local::now();
                if age::is_under_minimum_age(&value, i64::from(now.year()), now.month()) {
                    self.confirm_under16 = Some(value);
                    cx.notify();
                    return;
                }
                value
            }
        };
        let Some(api) = self.state.read(cx).core.api() else {
            return;
        };
        self.busy = true;
        self.error = None;
        self.birth.update(cx, |f, _| f.set_disabled(true));
        cx.notify();
        let body = json!({ "birth_month": value });
        cx.spawn_in(window, async move |this, cx| {
            let result = match run(async move { api.set_account_age(&body).await }).await {
                Ok(r) => r,
                Err(e) => Err(ApiError::Network(e.to_string())),
            };
            let _ = this.update_in(cx, |this, _, cx| {
                this.busy = false;
                this.birth.update(cx, |f, _| f.set_disabled(false));
                match result {
                    Ok(_) => {
                        this.confirm_under16 = None;
                        this.signin_event(Event::AgeDeclared, cx);
                    }
                    // below the minimum the server removes a new account:
                    // signed out, and the page says so
                    Err(e) if is_refusal(&e) => {
                        this.confirm_under16 = None;
                        this.signin_event(Event::AgeRefused, cx);
                    }
                    Err(e) => this.error = Some(login_error(&e)),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The page of a step (in place of the login form)
    pub(in crate::ui) fn step_card(
        &mut self,
        step: Step,
        p: &Palette,
        rtl: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        #[cfg(debug_assertions)]
        if let Some(v) = PREVIEW_CONFIRM.lock().ok().and_then(|mut p| p.take()) {
            self.confirm_under16 = Some(v);
        }
        if step != Step::AgeRequired {
            self.confirm_under16 = None;
        }
        let ar = rtl;
        let card = v_flex().w_full().max_w(px(400.)).gap(px(28.));
        let busy = self.busy;
        match step {
            Step::LoggingIn => {
                // the button shows that it is working
                let button = self.action_button(
                    "auth-step-wait",
                    p,
                    t("Log in").into_owned(),
                    true,
                    |_, _, _, _| {},
                    cx,
                );
                card.child(self.heading(p, ar, t("Logging you in…").into_owned(), None, window))
                    .child(self.actions(p, rtl, None, Some(button)))
            }
            Step::Onboarding => {
                let username = self.username.clone();
                let problem = self.error.clone();
                let field = self.field(
                    "auth-username",
                    p,
                    rtl,
                    t("Username").into_owned(),
                    None,
                    &username,
                    None,
                    problem,
                    window,
                    cx,
                );
                let back = self.back_button(
                    p,
                    rtl,
                    t("Cancel").into_owned(),
                    |this, _, _, cx| this.signin_event(Event::Cancel, cx),
                    cx,
                );
                let button = self.action_button(
                    "auth-step-username",
                    p,
                    t("Confirm").into_owned(),
                    busy,
                    |this, _, window, cx| this.choose_username(window, cx),
                    cx,
                );
                card.child(self.heading(p, ar, t("Choose a username").into_owned(), None, window))
                    .child(self.flow_text(
                        p,
                        rtl,
                        &t("Pick a username that you want people to be able to find you by. This can be changed later in your user settings."),
                        window,
                    ))
                    .child(v_flex().w_full().gap(px(20.)).child(field).child(self.actions(p, rtl, Some(back), Some(button))))
            }
            Step::AgeRequired if self.confirm_under16.is_some() => {
                let back = self.back_button(
                    p,
                    rtl,
                    t("Go back").into_owned(),
                    |this, _, _, cx| {
                        this.confirm_under16 = None;
                        cx.notify();
                    },
                    cx,
                );
                let button = self.action_button(
                    "auth-step-under16",
                    p,
                    t("Continue").into_owned(),
                    busy,
                    |this, _, window, cx| {
                        let value = this.confirm_under16.clone();
                        this.declare_age(value, window, cx);
                    },
                    cx,
                );
                let error = self.error_box(p, rtl);
                card.child(self.heading(
                    p,
                    ar,
                    t("The date you entered is under 16").into_owned(),
                    Some(t(age::UNDER_MINIMUM_CONFIRM_TEXT).into_owned()),
                    window,
                ))
                .children(error)
                .child(self.actions(p, rtl, Some(back), Some(button)))
            }
            Step::AgeRequired => {
                let label = text(
                    t("Month and year of birth").into_owned(),
                    13.,
                    20.,
                    FontWeight::SEMIBOLD,
                    p.fg_secondary,
                )
                .when(rtl, |d| d.text_right());
                let helper = text(
                    t("We keep only the month and year. They decide which content you can see.")
                        .into_owned(),
                    13.,
                    18.,
                    FontWeight::NORMAL,
                    p.fg_muted,
                )
                .when(rtl, |d| d.text_right());
                let field = v_flex()
                    .w_full()
                    .gap(px(8.))
                    .child(label)
                    .child(self.birth.clone())
                    .child(helper);
                let error = self.error_box(p, rtl);
                let back = self.back_button(
                    p,
                    rtl,
                    t("Log out").into_owned(),
                    |this, _, _, cx| this.signin_event(Event::Cancel, cx),
                    cx,
                );
                let button = self.action_button(
                    "auth-step-age",
                    p,
                    t("Continue").into_owned(),
                    busy,
                    |this, _, window, cx| this.declare_age(None, window, cx),
                    cx,
                );
                card.child(self.heading(
                    p,
                    ar,
                    t("Add your month and year of birth").into_owned(),
                    Some(t("We ask everyone once, to keep younger people safe.").into_owned()),
                    window,
                ))
                .child(
                    v_flex()
                        .w_full()
                        .gap(px(20.))
                        .child(field)
                        .children(error)
                        .child(self.actions(p, rtl, Some(back), Some(button))),
                )
            }
            Step::Refused => {
                let button = self.action_button(
                    "auth-step-refused",
                    p,
                    t("OK").into_owned(),
                    false,
                    |this, _, _, cx| this.signin_event(Event::Dismiss, cx),
                    cx,
                );
                card.child(self.heading(
                    p,
                    ar,
                    t("Sorry, we can't create your account").into_owned(),
                    Some(t(age::AGE_REFUSED_TEXT).into_owned()),
                    window,
                ))
                .child(self.actions(p, rtl, None, Some(button)))
            }
            Step::Failed => {
                let button = self.action_button(
                    "auth-step-failed",
                    p,
                    t("Try again").into_owned(),
                    false,
                    |this, _, _, cx| this.signin_event(Event::Dismiss, cx),
                    cx,
                );
                card.child(self.heading(
                    p,
                    ar,
                    t("Something went wrong").into_owned(),
                    Some(
                        t("We couldn't finish logging you in. Try again, and if it keeps happening, check your connection to Zrzur.")
                            .into_owned(),
                    ),
                    window,
                ))
                .child(self.actions(p, rtl, None, Some(button)))
            }
        }
    }
}

/// `isAgeRefusal`: the server refused the age (under the minimum)
fn is_refusal(e: &ApiError) -> bool {
    super::error_kind(e).as_deref() == Some("AgeRequirementNotMet")
        || age::is_age_refusal(&json!(e.to_string()))
}

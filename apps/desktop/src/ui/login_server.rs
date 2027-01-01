//! "Choose your server" (proposal 0087, point 1): a community that runs its
//! own Zrzur server signs in there. The box takes the address, looks for a
//! Zrzur server behind it (`zrzur_core::own_server`, which sends nothing of
//! the person) and then names the host it found: only "Continue" there
//! makes it the server of the sign-in page. Links never come by here.

use gpui::{
    App, AppContext as _, Context, Entity, FontWeight, IntoElement, ParentElement, Render, Styled,
    Subscription, WeakEntity, Window, div, prelude::FluentBuilder as _, px,
};
use gpui_component::{
    WindowExt as _,
    input::{InputEvent, InputState},
    v_flex,
};
use zrzur_core::own_server::{self, AddressError, CheckError, Found};
use zrzur_i18n::{Arg, t, t_args};

use super::LoginView;
use crate::runtime::run;
use crate::state::AppState;
use crate::ui::modals::frame::{self, Action, ActionVariant, Frame, Size};
use crate::ui::modals::kit;
use crate::ui::{colors, dir_text, is_rtl};

pub(super) fn open(
    state: Entity<AppState>,
    login: WeakEntity<LoginView>,
    window: &mut Window,
    cx: &mut App,
) {
    let view = cx.new(|cx| ServerDialog::new(state, login, window, cx));
    frame::open(window, cx, Size::Md, false, view.clone());
    view.read(cx)
        .address
        .clone()
        .update(cx, |s, cx| s.focus(window, cx));
    crate::ui::modals::dev_view(cx, &view, ServerDialog::dev);
}

struct ServerDialog {
    login: WeakEntity<LoginView>,
    address: Entity<InputState>,
    checking: bool,
    error: Option<String>,
    /// a Zrzur server is there: the person confirms its name
    found: Option<Found>,
    _subs: Vec<Subscription>,
}

/// A host in a sentence: kept left to right among Arabic words.
fn host_arg(host: &str) -> Arg<'static> {
    Arg::from(format!("\u{2068}{host}\u{2069}"))
}

pub(super) fn unreachable_text(host: &str) -> String {
    t_args(
        "{host} can't be reached. Check the address and your connection.",
        &[("host", host_arg(host))],
    )
}

fn address_text(e: AddressError) -> String {
    match e {
        AddressError::Empty => t("Please fill in this field."),
        AddressError::Invalid => {
            t("This is not a server address. One looks like chat.example.org.")
        }
        AddressError::Credentials => {
            t("Leave out everything before the @ sign: no name and no password.")
        }
        AddressError::NotEncrypted => {
            t("This address starts with http://, which is not encrypted. Try it with https://.")
        }
    }
    .into_owned()
}

fn check_text(e: &CheckError, host: &str) -> String {
    match e {
        CheckError::Unreachable => unreachable_text(host),
        CheckError::NotZrzur => t_args(
            "There is no Zrzur server at {host}.",
            &[("host", host_arg(host))],
        ),
        CheckError::Certificate => t_args(
            "The security certificate of {host} is not valid. The people who run this server have to renew it first.",
            &[("host", host_arg(host))],
        ),
        CheckError::TooOld { version } => {
            let (year, release) = own_server::OLDEST;
            t_args(
                "{host} runs Zrzur {version}. This app needs {oldest} or newer.",
                &[
                    ("host", host_arg(host)),
                    ("version", Arg::from(version.as_str())),
                    ("oldest", Arg::from(format!("{year}.{release}"))),
                ],
            )
        }
        CheckError::Moved { to } => t_args(
            "This address leads on to {host}. Enter that one if it is the server you mean.",
            &[("host", host_arg(to))],
        ),
    }
}

impl ServerDialog {
    fn new(
        state: Entity<AppState>,
        login: WeakEntity<LoginView>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        // another server than Zrzur's in use: its address stands there
        let api = state.read(cx).api_base.clone();
        let now = if zrzur_core::accounts::is_default_server(&api) {
            String::new()
        } else {
            own_server::shown_host(&api)
        };
        let address = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(now)
                .placeholder("chat.example.org")
        });
        let subs = vec![cx.subscribe_in(
            &address,
            window,
            |this: &mut Self, _, ev: &InputEvent, window, cx| match ev {
                InputEvent::Change => {
                    this.error = None;
                    cx.notify();
                }
                InputEvent::PressEnter { .. } => this.connect(window, cx),
                _ => {}
            },
        )];
        Self {
            login,
            address,
            checking: false,
            error: None,
            found: None,
            _subs: subs,
        }
    }

    /// Development commands: `type <address>`, `ok`, `back`.
    fn dev(&mut self, cmd: &str, arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            "type" => self
                .address
                .update(cx, |s, cx| s.set_value(arg.to_owned(), window, cx)),
            "ok" if self.found.is_some() => self.accept(window, cx),
            "ok" => self.connect(window, cx),
            "back" => self.back(window, cx),
            _ => {}
        }
        cx.notify();
    }

    /// "Connect": reads the address, then looks for a Zrzur server there.
    fn connect(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.checking || self.found.is_some() {
            return;
        }
        let address = match own_server::parse(&self.address.read(cx).value()) {
            Ok(address) => address,
            Err(e) => {
                self.error = Some(address_text(e));
                cx.notify();
                return;
            }
        };
        if address.is_default() {
            return self.use_server(crate::DEFAULT_API, window, cx);
        }
        self.error = None;
        self.checking = true;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let host = address.host.clone();
            let result = run(async move { own_server::check(&address).await })
                .await
                .unwrap_or(Err(CheckError::Unreachable));
            let _ = this.update(cx, |this, cx| {
                this.checking = false;
                match result {
                    Ok(found) => this.found = Some(found),
                    Err(e) => this.error = Some(check_text(&e, &host)),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.found = None;
        self.address.update(cx, |s, cx| s.focus(window, cx));
        cx.notify();
    }

    /// "Continue" under the host found.
    fn accept(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(found) = self.found.take() {
            self.use_server(&found.api, window, cx);
        }
    }

    fn use_server(&mut self, api: &str, window: &mut Window, cx: &mut Context<Self>) {
        window.close_dialog(cx);
        let _ = self
            .login
            .update(cx, |login, cx| login.change_server(api, window, cx));
    }
}

/// A button's work on the dialog.
fn on(
    view: &WeakEntity<ServerDialog>,
    f: fn(&mut ServerDialog, &mut Window, &mut Context<ServerDialog>),
) -> impl Fn(&mut Window, &mut App) + 'static {
    let view = view.clone();
    move |window, cx| {
        let _ = view.update(cx, |this, cx| f(this, window, cx));
    }
}

impl Render for ServerDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let rtl = is_rtl();
        let weak = cx.entity().downgrade();
        if let Some(found) = &self.found {
            let warning = |s: &str| {
                div()
                    .w_full()
                    .text_size(px(14.))
                    .line_height(px(20.))
                    .text_color(p.warning)
                    .when(rtl, |d| d.text_right())
                    .child(dir_text::says(s))
            };
            return Frame::new("own-server-confirm")
                .title(t("Connect to this server?").into_owned())
                .description(t("Your email, password and messages go to this server. Continue only if you know who runs it.").into_owned())
                .show_close(false)
                .action(Action::new(t("Back").into_owned()).variant(ActionVariant::Secondary).on_click(on(&weak, Self::back)))
                .action(Action::new(t("Continue").into_owned()).on_click(on(&weak, Self::accept)))
                .child(
                    v_flex()
                        .w_full()
                        .gap(px(12.))
                        .child(
                            div()
                                .w_full()
                                .text_size(px(18.))
                                .line_height(px(26.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(p.fg_primary)
                                .when(rtl, |d| d.text_right())
                                .child(found.host.clone()),
                        )
                        .when(own_server::has_foreign_letters(&found.host), |d| {
                            d.child(warning(&t("This address has letters of another alphabet in it. Make sure it is the one you were given.")))
                        })
                        .when(!found.encrypted, |d| {
                            d.child(warning(&t("This connection is not encrypted. Anyone on the same network can read what you send, your password too.")))
                        }),
                );
        }
        let mut field = kit::field("own-server-address", &self.address)
            .ltr()
            .label(t("Server address").into_owned())
            .disabled(self.checking)
            .invalid(self.error.is_some());
        if let Some(e) = &self.error {
            field = field.helper(e.clone());
        }
        Frame::new("own-server")
            .title(t("Choose your server").into_owned())
            .description(
                t("Does your community run its own Zrzur server? Enter its address.").into_owned(),
            )
            .disabled(self.checking)
            .action(
                Action::new(t("Use zrzur.com").into_owned())
                    .variant(ActionVariant::Secondary)
                    .on_click(on(&weak, |this, window, cx| {
                        this.use_server(crate::DEFAULT_API, window, cx)
                    })),
            )
            .action(
                Action::new(t("Connect").into_owned())
                    .loading(self.checking)
                    .on_click(on(&weak, Self::connect)),
            )
            .child(field.render(window, cx))
    }
}

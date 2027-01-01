//! My account → Devices, ported from the web's `settings/user/Sessions.tsx`
//! (`ManageCurrentSession`, `SessionActions`, `ListOtherSessions`,
//! `SessionIcon`): this device with rename and log out, "Log out other
//! sessions", then the other devices.

use gpui::{
    AppContext, Context, Entity, IntoElement, ParentElement, Render, SharedString,
    StatefulInteractiveElement, Styled, Window, div, px,
};
use gpui_component::{
    WindowExt as _,
    button::{Button, ButtonVariants as _},
    input::InputState,
    v_flex,
};
use gpui_kit_assets::IconName as L;
use zrzur_core::models as v0;
use zrzur_i18n::t;

use super::parts::{self, Variant, hrow, row, row_button, section};
use crate::state::AppState;
use crate::ui::modals::{error_line, footer};
use crate::ui::{api_call, colors, time};

pub struct SessionsPage {
    state: Entity<AppState>,
    sessions: Option<Vec<v0::SessionInfo>>,
    error: Option<String>,
}

impl SessionsPage {
    pub fn new(state: Entity<AppState>, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            state,
            sessions: None,
            error: None,
        };
        this.load(cx);
        this
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        api_call(
            &self.state,
            cx,
            |api| async move { api.sessions().await },
            |this: &mut Self, r, cx| {
                match r {
                    Ok(mut list) => {
                        list.sort_by(|a, b| b.id.cmp(&a.id));
                        this.sessions = Some(list);
                        this.error = None;
                    }
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }

    fn current_id(&self, cx: &Context<Self>) -> Option<String> {
        // (lane features) the session of the account that is open (the
        // remembered "current" one can be another person's)
        let s = self.state.read(cx);
        let me = s.store.me.as_deref();
        s.accounts
            .list
            .iter()
            .find(|a| Some(a.user_id.as_str()) == me)
            .or_else(|| s.accounts.current())
            .map(|a| a.session_id.clone())
    }

    fn log_out(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        let current = self.current_id(cx);
        if id.is_some() && id == current {
            self.state.update(cx, |s, cx| {
                s.close_settings(cx);
                s.sign_out(cx);
            });
            return;
        }
        api_call(
            &self.state,
            cx,
            move |api| async move {
                match id {
                    Some(id) => api.revoke_session(&id).await,
                    None => api.revoke_all_sessions(false).await,
                }
            },
            |this: &mut Self, r, cx| {
                if let Err(e) = r {
                    this.error = Some(e);
                }
                this.load(cx);
            },
        );
    }
}

/// `SessionIcon`: a phone for Android / iOS / mobile, a question mark
/// without a name, else a desktop.
fn device_icon(name: &str) -> L {
    let n = name.to_lowercase();
    if n.is_empty() {
        L::CircleQuestionMark
    } else if n.contains("android")
        || n.contains("ios")
        || n.contains("iphone")
        || n.contains("ipad")
        || n.contains("mobile")
    {
        L::Smartphone
    } else {
        L::Monitor
    }
}

/// (lane features) the name this app gives its sessions (login.rs
/// `session_name`: "Zrzur Desktop on {os}").
fn this_device_name() -> String {
    use zrzur_logic::client::session_name::{
        DESKTOP_DEVICE, FRIENDLY_NAME, FRIENDLY_NAME_UNKNOWN, desktop_os_name,
    };
    match desktop_os_name(std::env::consts::OS) {
        Some(os) => zrzur_i18n::t_args(
            FRIENDLY_NAME,
            &[("name", DESKTOP_DEVICE.into()), ("os", os.into())],
        ),
        None => t(FRIENDLY_NAME_UNKNOWN).into_owned(),
    }
}

/// `SessionName`: a name an app gave itself at sign-in, in the language in use
/// now; a name the person chose, as it is.
fn shown_name(name: &str) -> String {
    match zrzur_logic::client::session_name::device_of(name) {
        Some((app, os)) if app == "Zrzur Desktop" => {
            zrzur_i18n::t_args("Zrzur Desktop on {os}", &[("os", os.into())])
        }
        Some((app, os)) => zrzur_i18n::t_args(
            zrzur_logic::client::session_name::FRIENDLY_NAME,
            &[("name", app.into()), ("os", os.into())],
        ),
        None => capitalise(name),
    }
}

/// `Capitalise`: the first letter upper case.
fn capitalise(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => String::new(),
    }
}

impl Render for SessionsPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let current = self.current_id(cx);
        let Some(list) = self.sessions.clone() else {
            let msg = match &self.error {
                Some(e) => format!("{} {e}", t("We could not load your sessions.")),
                None => t("Loading…").into_owned(),
            };
            return parts::page().child(parts::note(&p, msg)).into_any_element();
        };
        let (this_device, others): (Vec<_>, Vec<_>) = list
            .into_iter()
            .partition(|s| Some(&s.id) == current.as_ref());

        // `SessionActions`: the quiet pencil, then Log out
        let actions = |s: &v0::SessionInfo, cx: &mut Context<Self>| {
            let id = s.id.clone();
            let id2 = s.id.clone();
            let name = s.name.clone();
            let st = self.state.clone();
            let st2 = self.state.clone();
            let page = cx.entity();
            let page2 = cx.entity();
            let target = crate::ui::modals::account::SessionTarget {
                id: s.id.clone(),
                name: s.name.clone(),
                current: Some(&s.id) == current.as_ref(),
            };
            hrow()
                .gap(px(4.))
                .items_center()
                .child(
                    parts::toolbar_button(
                        &p,
                        SharedString::from(format!("rename-{id}")),
                        L::Pencil,
                        18.,
                    )
                    .on_click(move |_, window, cx| {
                        // `rename_session` (modals/account.rs); the list reloads after
                        let page = page.clone();
                        crate::ui::modals::account::open_rename_session(
                            window,
                            cx,
                            &st,
                            id.clone(),
                            name.clone(),
                            move |_, cx| {
                                page.update(cx, |p, cx| p.load(cx));
                            },
                        );
                    }),
                )
                .child(
                    row_button(
                        &p,
                        SharedString::from(format!("logout-{id2}")),
                        t("Log out"),
                        Variant::Tonal,
                    )
                    .on_click(move |_, window, cx| {
                        // `sign_out_sessions` for one session
                        let page = page2.clone();
                        crate::ui::modals::account::open_sign_out_sessions(
                            window,
                            cx,
                            &st2,
                            Some(target.clone()),
                            move |_, cx| {
                                page.update(cx, |p, cx| p.load(cx));
                            },
                        );
                    }),
                )
        };

        let mut current_section = section(t("This device"));
        for s in &this_device {
            current_section = current_section.row(
                row(
                    SharedString::from(format!("session-{}", s.id)),
                    shown_name(&s.name),
                )
                .icon(device_icon(&s.name))
                .control(actions(s, cx)),
            );
        }
        // (lane features) `ManageCurrentSession` always draws this device's
        // row; when the list does not name it (a session this app was not
        // signed in with), the name this app signs in with, without actions
        if this_device.is_empty() {
            current_section = current_section
                .row(row("session-this", shown_name(&this_device_name())).icon(L::Monitor));
        }
        if !others.is_empty() {
            let page = cx.entity();
            let st = self.state.clone();
            current_section = current_section.row(
                row("session-logout-others", t("Log out other sessions"))
                    .icon(L::LogOut)
                    .danger(true)
                    .navigational()
                    .on_click(move |window, cx| {
                        // `sign_out_sessions` for all the others (asks an MFA ticket)
                        let page = page.clone();
                        crate::ui::modals::account::open_sign_out_sessions(
                            window,
                            cx,
                            &st,
                            None,
                            move |_, cx| {
                                page.update(cx, |p, cx| p.load(cx));
                            },
                        );
                    }),
            );
        }

        let mut other_section = section(t("Other devices"));
        if others.is_empty() {
            other_section = other_section
                .row(row("session-none", t("No other device is signed in.")).icon(L::CircleCheck));
        }
        for s in &others {
            let seen = chrono::DateTime::parse_from_rfc3339(&s.last_seen.format().to_string())
                .map(|d| time::relative(d.timestamp()))
                .unwrap_or_default();
            other_section = other_section.row(
                row(
                    SharedString::from(format!("session-{}", s.id)),
                    shown_name(&s.name),
                )
                .icon(device_icon(&s.name))
                .description(t("Last used <0/>").replace("<0/>", &seen))
                .control(actions(s, cx)),
            );
        }

        parts::page()
            .child(current_section.render(&p))
            .child(other_section.render(&p))
            .children(
                self.error
                    .clone()
                    .map(|e| parts::note(&p, e).text_color(p.error)),
            )
            .into_any_element()
    }
}

/// The web's `rename_session` dialog.
struct RenameDialog {
    state: Entity<AppState>,
    page: Entity<SessionsPage>,
    id: String,
    name: Entity<InputState>,
    busy: bool,
    error: Option<String>,
}

impl RenameDialog {
    fn open(
        state: Entity<AppState>,
        page: Entity<SessionsPage>,
        id: String,
        name: String,
        window: &mut Window,
        cx: &mut gpui::App,
    ) {
        let view = cx.new(|cx| {
            let input = cx.new(|cx| InputState::new(window, cx).default_value(name));
            RenameDialog {
                state,
                page,
                id,
                name: input,
                busy: false,
                error: None,
            }
        });
        crate::ui::modals::show(
            window,
            cx,
            Some(t("Rename session").into_owned()),
            440.,
            view,
        );
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.name.read(cx).value().trim().to_owned();
        if name.is_empty() || self.busy {
            return;
        }
        self.busy = true;
        cx.notify();
        let id = self.id.clone();
        crate::ui::modals::call(
            &self.state,
            window,
            cx,
            move |api| async move { api.rename_session(&id, &name).await },
            |this: &mut Self, r, window, cx| {
                this.busy = false;
                match r {
                    Ok(_) => {
                        this.page.update(cx, |p, cx| p.load(cx));
                        window.close_dialog(cx);
                    }
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }
}

impl Render for RenameDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .gap_3()
            .child(
                crate::ui::kit::TextField::new("session-name", &self.name)
                    .label(t("Name").into_owned())
                    .disabled(self.busy),
            )
            .child(error_line(cx, self.error.as_ref()))
            .child(div())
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
                            .on_click(cx.listener(|this, _, window, cx| this.save(window, cx))),
                    ),
            )
    }
}

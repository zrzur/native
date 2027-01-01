//! (lane qr) "Sign in with your phone" (proposal 0058 D2): the page asks
//! the server for a QR handoff, draws `zrzur://qr-sign-in?code=…` as a QR
//! with the handoff's two-digit number beside it, and claims every two
//! seconds. The phone, signed in, scans the code and picks the number; the
//! next claim brings this app its own new session. A code lives five
//! minutes; when it runs out (or the phone picked a wrong number, which ends
//! it on the server) a new one is drawn. Nothing is asked before the server
//! is approved (`server_ok`), and leaving the panel stops the claims.

use std::time::Duration;

use gpui::{
    Bounds, Context, Div, FontWeight, IntoElement, ParentElement, Styled, TextAlign, Window,
    canvas, div, point, prelude::*, px, size,
};
use gpui_component::v_flex;
use serde_json::Value;
use zrzur_core::models as v0;
use zrzur_i18n::t;

use super::{LoginView, paragraph, row};
use crate::runtime::run;
use crate::theme::Palette;

/// The button is in development builds only until a published phone app can
/// scan the code (none can on 2026-12-24); then this becomes `true`
pub(super) const PHONE_CAN_SCAN: bool = cfg!(debug_assertions);

/// How often the waiting app asks (as Zrzur Voice does)
const CLAIM_EVERY: Duration = Duration::from_secs(2);
/// Side of the drawn code, quiet zone included
const QR_SIDE: f32 = 224.;

/// A code on screen
pub(super) struct QrCode {
    code: String,
    secret: String,
    number: u8,
    /// dark modules, row by row, `side` × `side`
    modules: Vec<bool>,
    side: usize,
}

/// The panel's state
pub(super) enum QrPanel {
    /// asking the server for a code
    Starting,
    Showing(QrCode),
    /// the server could not be reached or refused; "Try again" starts over
    Failed(String),
}

/// The link the phone's scanner takes (mobile `src/auth/qrSignIn.ts`)
pub(crate) fn qr_link(code: &str) -> String {
    format!("zrzur://qr-sign-in?code={code}")
}

/// The QR's modules for `text` (medium error correction, as phone cameras
/// read best at arm's length): the side and the dark modules row by row
pub(crate) fn qr_matrix(text: &str) -> Option<(usize, Vec<bool>)> {
    let qr = qrcodegen::QrCode::encode_text(text, qrcodegen::QrCodeEcc::Medium).ok()?;
    let side = qr.size() as usize;
    let mut modules = Vec::with_capacity(side * side);
    for y in 0..side as i32 {
        for x in 0..side as i32 {
            modules.push(qr.get_module(x, y));
        }
    }
    Some((side, modules))
}

/// A started handoff as the server answers it (`code`, `secret`, `number`)
pub(crate) fn read_started(value: &Value) -> Option<(String, String, u8)> {
    let code = value.get("code")?.as_str()?.to_owned();
    let secret = value.get("secret")?.as_str()?.to_owned();
    let number = u8::try_from(value.get("number")?.as_u64()?)
        .ok()
        .filter(|n| (10..=99).contains(n))?;
    let valid = code.len() == 24
        && code
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    valid.then_some((code, secret, number))
}

/// What a claim answered
#[derive(Debug, PartialEq)]
pub(crate) enum Claimed {
    Waiting,
    Session(Box<v0::Session>),
}

/// A claim answered after the panel closed: the token of the session it got,
/// which no one will use, so it is signed out (security re-check N2)
pub(crate) fn unused_session_token(value: Value) -> Option<String> {
    match read_claim(value)? {
        Claimed::Session(session) => Some(session.token),
        Claimed::Waiting => None,
    }
}

pub(crate) fn read_claim(value: Value) -> Option<Claimed> {
    match value.get("result")?.as_str()? {
        "Waiting" => Some(Claimed::Waiting),
        "Success" => serde_json::from_value::<v0::Session>(value)
            .ok()
            .map(|s| Claimed::Session(Box::new(s))),
        _ => None,
    }
}

/// The platform a QR handoff names (the server accepts only these three)
pub(crate) fn qr_platform() -> &'static str {
    if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else {
        "linux"
    }
}

impl LoginView {
    /// The code names no server and the phone app signs in to Zrzur's own:
    /// on another one no phone could approve it, so it is not offered there
    /// (a local development stack aside)
    pub(super) fn qr_offered(&self, cx: &gpui::App) -> bool {
        let api = &self.state.read(cx).api_base;
        PHONE_CAN_SCAN
            && (zrzur_core::accounts::is_default_server(api)
                || url::Url::parse(api).is_ok_and(|u| zrzur_core::net_policy::is_loopback(&u)))
    }

    /// Open the panel and draw a first code
    pub(super) fn qr_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.server_ok || self.busy || !self.qr_offered(cx) {
            return;
        }
        self.error = None;
        self.qr_start(window, cx);
    }

    /// Back to the form: the claims stop (their generation is over)
    pub(super) fn qr_close(&mut self, cx: &mut Context<Self>) {
        self.qr = None;
        self.qr_generation += 1;
        cx.notify();
    }

    fn qr_start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.qr_generation += 1;
        let generation = self.qr_generation;
        self.qr = Some(QrPanel::Starting);
        cx.notify();
        let api = zrzur_core::Api::new(&self.state.read(cx).api_base);
        cx.spawn_in(window, async move |this, cx| {
            // a QR handoff names only the platform; the server builds the
            // session name and the phone writes its own line from it
            let name = qr_platform().to_string();
            let started = match run({
                let api = api.clone();
                async move { api.handoff_start_qr(&name).await }
            })
            .await
            {
                Ok(Ok(value)) => {
                    read_started(&value).ok_or_else(|| t("Something went wrong.").into_owned())
                }
                Ok(Err(e)) => Err(crate::errors::error_text(&e)),
                Err(e) => Err(e.to_string()),
            };
            let shown = this.update_in(cx, |this, _, cx| {
                if this.qr_generation != generation {
                    return None;
                }
                let shown = match started {
                    Ok((code, secret, number)) => match qr_matrix(&qr_link(&code)) {
                        Some((side, modules)) => {
                            this.qr = Some(QrPanel::Showing(QrCode {
                                code: code.clone(),
                                secret: secret.clone(),
                                number,
                                modules,
                                side,
                            }));
                            Some((code, secret))
                        }
                        None => {
                            this.qr =
                                Some(QrPanel::Failed(t("Something went wrong.").into_owned()));
                            None
                        }
                    },
                    Err(e) => {
                        this.qr = Some(QrPanel::Failed(e));
                        None
                    }
                };
                cx.notify();
                shown
            });
            let Ok(Some((code, secret))) = shown else {
                return;
            };
            // claim until signed in, the code runs out, or the panel closes
            loop {
                cx.background_executor().timer(CLAIM_EVERY).await;
                let alive = this
                    .update_in(cx, |this, _, _| this.qr_generation == generation)
                    .unwrap_or(false);
                if !alive {
                    return;
                }
                let claim = run({
                    let (api, code, secret) = (api.clone(), code.clone(), secret.clone());
                    async move { api.handoff_claim(&code, &secret).await }
                })
                .await;
                let mut claim = Some(claim);
                let next = this.update_in(cx, |this, window, cx| {
                    if this.qr_generation != generation {
                        return false;
                    }
                    let Some(claim) = claim.take() else {
                        return false;
                    };
                    match claim {
                        Ok(Ok(value)) => match read_claim(value) {
                            Some(Claimed::Waiting) => true,
                            Some(Claimed::Session(session)) => {
                                this.qr = None;
                                this.qr_generation += 1;
                                this.state.update(cx, |s, cx| s.signed_in(*session, cx));
                                cx.notify();
                                false
                            }
                            None => true,
                        },
                        // ran out, used, or ended by a wrong number on the phone: a new code
                        Ok(Err(e))
                            if super::auth::error_kind(&e).as_deref() == Some("NotFound") =>
                        {
                            this.qr_start(window, cx);
                            false
                        }
                        Ok(Err(e))
                            if super::auth::error_kind(&e).as_deref()
                                == Some("InvalidCredentials") =>
                        {
                            // the phone's session ended before the claim
                            this.qr = Some(QrPanel::Failed(crate::errors::error_text(&e)));
                            cx.notify();
                            false
                        }
                        // offline for a moment: keep asking
                        _ => true,
                    }
                });
                if !matches!(next, Ok(true)) {
                    // the panel closed (or another sign-in won) while this claim
                    // was on its way: a session it got is used by no one, so it
                    // signs itself out instead of staying in the list (re-check N2)
                    if let Some(Ok(Ok(value))) = claim {
                        if let Some(token) = unused_session_token(value) {
                            let api = api.with_token(Some(&token));
                            let _ = run(async move { api.logout().await }).await;
                        }
                    }
                    return;
                }
            }
        })
        .detach();
    }

    /// "Sign in with your phone" under Log in: an outline button, the
    /// same height and corners as the main one
    pub(super) fn qr_button(
        &mut self,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        div()
            .id("auth-qr")
            .flex()
            .w_full()
            .h(px(44.))
            .items_center()
            .justify_center()
            .rounded(px(12.))
            .border_1()
            .border_color(p.border_soft)
            .text_size(px(15.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(p.fg_primary)
            .cursor_pointer()
            .hover(|s| s.bg(p.hover))
            .active(|s| s.bg(p.selected))
            .child(t("Sign in with your phone").into_owned())
            .on_click(cx.listener(|this, _, window, cx| this.qr_open(window, cx)))
    }

    /// The panel in the card's place: the code, the number, the steps
    pub(super) fn qr_card(
        &mut self,
        p: &Palette,
        rtl: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let ar = rtl;
        let align = if ar {
            TextAlign::Right
        } else {
            TextAlign::Left
        };
        let mut card = v_flex().w_full().max_w(px(400.)).gap(px(24.)).child(self.heading(
            p,
            ar,
            t("Sign in with your phone").into_owned(),
            Some(t("On your phone, open Zrzur, go to Settings, Sessions, then Sign in on a computer, and scan this code.").into_owned()),
            window,
        ));
        match &self.qr {
            Some(QrPanel::Showing(qr)) => {
                let (side, modules) = (qr.side, qr.modules.clone());
                let code = canvas(
                    |_, _, _| {},
                    move |bounds: Bounds<gpui::Pixels>, _, window, _| {
                        // four modules of quiet zone, white behind, as scanners expect
                        let cells = side as f32 + 8.;
                        let unit = f32::from(bounds.size.width) / cells;
                        let dark = gpui::black();
                        for y in 0..side {
                            for x in 0..side {
                                if modules[y * side + x] {
                                    let at = point(
                                        bounds.origin.x + px((x as f32 + 4.) * unit),
                                        bounds.origin.y + px((y as f32 + 4.) * unit),
                                    );
                                    // a hair wider than a module, so no seams show between neighbours
                                    window.paint_quad(gpui::fill(
                                        Bounds::new(at, size(px(unit + 0.5), px(unit + 0.5))),
                                        dark,
                                    ));
                                }
                            }
                        }
                    },
                )
                .size(px(QR_SIDE));
                let number = div()
                    .text_size(px(28.))
                    .line_height(px(36.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(p.header_primary)
                    .child(format!("{:02}", qr.number));
                card = card
                    .child(
                        row(rtl).w_full().justify_center().child(
                            div().size(px(QR_SIDE)).rounded(px(16.)).overflow_hidden().bg(gpui::white()).child(code),
                        ),
                    )
                    .child(
                        v_flex()
                            .w_full()
                            .items_center()
                            .gap(px(4.))
                            .child(paragraph(
                                &t("Then choose this number on your phone"),
                                15.,
                                if ar { 26. } else { 24. },
                                FontWeight::NORMAL,
                                p.fg_secondary,
                                400.,
                                TextAlign::Center,
                                window,
                            ))
                            .child(number),
                    )
                    .child(paragraph(
                        &t("The code changes every five minutes. Never show it to anyone or send it."),
                        13.,
                        if ar { 22. } else { 20. },
                        FontWeight::NORMAL,
                        p.fg_muted,
                        400.,
                        align,
                        window,
                    ));
            }
            Some(QrPanel::Failed(e)) => {
                let e = e.clone();
                card = card
                    .child(paragraph(
                        &e,
                        15.,
                        if ar { 26. } else { 24. },
                        FontWeight::NORMAL,
                        p.error,
                        400.,
                        align,
                        window,
                    ))
                    .child(
                        row(rtl).w_full().child(
                            Self::help_link("auth-qr-retry", p, t("Try again").into_owned())
                                .on_click(
                                    cx.listener(|this, _, window, cx| this.qr_start(window, cx)),
                                ),
                        ),
                    );
            }
            _ => {
                // the code's place, kept so the page does not jump when it arrives
                card = card.child(
                    row(rtl)
                        .w_full()
                        .justify_center()
                        .child(div().size(px(QR_SIDE)).rounded(px(16.)).bg(p.field)),
                );
            }
        }
        card.child(
            row(rtl).w_full().child(
                Self::help_link(
                    "auth-qr-back",
                    p,
                    t("Sign in with email instead").into_owned(),
                )
                .on_click(cx.listener(|this, _, _, cx| this.qr_close(cx))),
            ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_link_is_the_one_the_phone_takes() {
        assert_eq!(
            qr_link("AbCdEfGhIjKlMnOpQr_-1234"),
            "zrzur://qr-sign-in?code=AbCdEfGhIjKlMnOpQr_-1234"
        );
        let (side, modules) = qr_matrix(&qr_link("AbCdEfGhIjKlMnOpQr_-1234")).unwrap();
        assert!(side >= 21);
        assert_eq!(modules.len(), side * side);
        // the three finder squares: the top-left module is dark
        assert!(modules[0]);
    }

    #[test]
    fn a_started_handoff_is_read_safely() {
        let ok = json!({ "code": "AbCdEfGhIjKlMnOpQr_-1234", "secret": "s", "expires_in": 300, "number": 42 });
        assert_eq!(
            read_started(&ok),
            Some(("AbCdEfGhIjKlMnOpQr_-1234".into(), "s".into(), 42))
        );
        // a server without QR handoffs answers no number
        assert_eq!(
            read_started(&json!({ "code": "AbCdEfGhIjKlMnOpQr_-1234", "secret": "s" })),
            None
        );
        assert_eq!(
            read_started(&json!({ "code": "short", "secret": "s", "number": 42 })),
            None
        );
        assert_eq!(
            read_started(
                &json!({ "code": "AbCdEfGhIjKlMnOpQr_-1234", "secret": "s", "number": 7 })
            ),
            None
        );
    }

    #[test]
    fn a_claim_is_read() {
        assert_eq!(
            read_claim(json!({ "result": "Waiting" })),
            Some(Claimed::Waiting)
        );
        assert_eq!(read_claim(json!({ "result": "Other" })), None);
        let session = json!({ "result": "Success", "_id": "S", "user_id": "U", "token": "T", "name": "Zrzur", "last_seen": "2026-12-22T00:00:00.000Z" });
        assert!(matches!(read_claim(session), Some(Claimed::Session(_))));
    }

    #[test]
    fn a_late_session_is_signed_out_with_its_own_token() {
        let session = json!({ "result": "Success", "_id": "S", "user_id": "U", "token": "T", "name": "Zrzur", "last_seen": "2026-12-22T00:00:00.000Z" });
        assert_eq!(unused_session_token(session).as_deref(), Some("T"));
        assert_eq!(unused_session_token(json!({ "result": "Waiting" })), None);
    }
}

//! (lane passkey) FlowLogin's `passkeySignIn`: "Sign in with a passkey"
//! asks the system to pick a passkey and unlock it, then signs in with it.
//! A passkey is both steps, so no code follows. A closed dialog says
//! nothing; anything else shows under the form (`passkeyError`).

use gpui::{Context, Window};
use serde_json::json;

use super::LoginView;
use crate::ui::passkey_flow;

impl LoginView {
    /// `passkeySignIn(keep)`; `keep` = "Keep my account" after a refusal.
    pub(super) fn passkey_sign_in(
        &mut self,
        keep: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            return;
        }
        let Some(app) = self.passkey_app.clone() else {
            return;
        };
        self.passkey_error = None;
        self.passkey_last = true;
        self.error = None;
        // no QR panel while the system asks for a passkey (re-check N1)
        self.qr = None;
        self.qr_generation += 1;
        self.busy = true;
        cx.notify();
        let hwnd = passkey_flow::hwnd_of(window);
        let base = self.state.read(cx).api_base.clone();
        let api = zrzur_core::Api::new(&base);
        cx.spawn_in(window, async move |this, cx| {
            let result = crate::runtime::run(passkey_flow::sign_in_assertion(api, app, hwnd)).await;
            let _ = this.update_in(cx, |this, window, cx| {
                // another server was chosen meanwhile: this passkey is not for it
                if this.state.read(cx).api_base != base {
                    return;
                }
                this.busy = false;
                match result {
                    Ok(Ok(passkey)) => {
                        let mut body = json!({ "passkey": passkey });
                        if keep {
                            body["keep_account"] = json!(true);
                        }
                        this.log_in(body, window, cx);
                    }
                    Ok(Err(e)) if e.is_cancelled() => {}
                    Ok(Err(e)) => this.passkey_error = Some(e.text()),
                    Err(e) => this.passkey_error = Some(e.to_string()),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

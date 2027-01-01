//! (lane passkey) The web's `components/client/passkeys.ts` for the app:
//! `getPasskeyAssertion` (sign in) and `createPasskey` (add one in
//! settings), with the system's passkey dialog (`platform::passkey`) in
//! place of `navigator.credentials`. Used by `login_passkey.rs` and
//! `settings/passkeys.rs`. Nothing here logs a challenge, a credential id
//! or a signature.

use zrzur_core::routes_passkey::{
    self as routes, DataPasskeyRegister, PasskeyAssertion, PasskeyChallenge,
};
use zrzur_core::{Api, ApiError};
use zrzur_i18n::t;
use zrzur_logic::client::passkeys as logic;

use crate::platform::passkey::{self as device, Failure};

/// Why a passkey ceremony gave nothing.
#[derive(Debug)]
pub enum PasskeyError {
    /// The server refused or could not be reached
    Api(ApiError),
    /// The system dialog: closed, already there, unsupported, failed
    Device(Failure),
}

impl PasskeyError {
    /// The person closed the dialog (`"PasskeyCancelled"`): nothing is said.
    pub fn is_cancelled(&self) -> bool {
        matches!(self, PasskeyError::Device(Failure::Cancelled))
    }

    /// What the page says (`TranslatedError`; `PasskeyExists` has its own
    /// line in settings).
    pub fn text(&self) -> String {
        match self {
            PasskeyError::Api(e) => crate::errors::error_text(e),
            PasskeyError::Device(Failure::Exists) => {
                t("This device already has a passkey for your account.").into_owned()
            }
            PasskeyError::Device(_) => t("Something went wrong").into_owned(),
        }
    }
}

/// The web's `passkeysSupported()`: the system has passkeys and the
/// instance's address can carry them (`hostTakesPasskeys`: not an IP;
/// the server's own rule for http).
pub fn supported(app: &str) -> bool {
    device::available()
        && routes::relying_party(app).is_some_and(|(id, _)| logic::host_takes_passkeys(&id))
}

/// The native window handle of a GPUI window (0 when unknown), so the
/// system dialog sits over the app.
pub fn hwnd_of(window: &gpui::Window) -> isize {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match HasWindowHandle::window_handle(window).map(|h| h.as_raw()) {
        #[cfg(windows)]
        Ok(RawWindowHandle::Win32(h)) => h.hwnd.get(),
        _ => 0,
    }
}

fn logic_challenge(c: &PasskeyChallenge) -> logic::Challenge {
    logic::Challenge {
        challenge: c.challenge.clone(),
        rp_id: c.rp_id.clone(),
        user: c.user.as_ref().map(|u| logic::ChallengeUser {
            id: u.id.clone(),
            name: u.name.clone(),
        }),
        exclude: Some(c.exclude.clone()),
    }
}

/// The origin the server checks in the client data, from the instance's
/// `app` address.
fn origin_of(app: &str) -> Result<String, PasskeyError> {
    routes::relying_party(app)
        .map(|(_, origin)| origin)
        .ok_or(PasskeyError::Device(Failure::Unsupported))
}

/// Runs a blocking system call off the async runtime's workers.
async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, Failure> + Send + 'static,
) -> Result<T, PasskeyError> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|_| PasskeyError::Device(Failure::Failed("task".into())))?
        .map_err(PasskeyError::Device)
}

/// `getPasskeyAssertion`: a sign-in challenge from the server (no session
/// needed), signed by a passkey the person picks in the system dialog.
/// Run on the core runtime (`crate::runtime::run`).
pub async fn sign_in_assertion(
    api: Api,
    app: String,
    hwnd: isize,
) -> Result<PasskeyAssertion, PasskeyError> {
    let origin = origin_of(&app)?;
    let challenge = api
        .passkey_sign_in_challenge()
        .await
        .map_err(PasskeyError::Api)?;
    // (secfix) only this instance's own relying party
    if !routes::rp_matches(&challenge.rp_id, &app, api.base()) {
        return Err(PasskeyError::Device(Failure::Unsupported));
    }
    let options = logic::get_options(&logic_challenge(&challenge))
        .ok_or(PasskeyError::Device(Failure::Failed("challenge".into())))?;
    let sent = challenge.challenge.clone();
    let answer = blocking(move || device::get_assertion(hwnd, &options, &sent, &origin)).await?;
    let a = logic::assertion(
        &answer.raw_id,
        &answer.client_data_json,
        &answer.authenticator_data,
        &answer.signature,
    );
    Ok(PasskeyAssertion {
        id: a.id,
        client_data_json: a.client_data_json,
        authenticator_data: a.authenticator_data,
        signature: a.signature,
    })
}

/// `createPasskey`: a register challenge (with the MFA ticket), the system
/// dialog makes the passkey, the server keeps it under `name`.
pub async fn add_passkey(
    api: Api,
    app: String,
    hwnd: isize,
    ticket: String,
    name: String,
) -> Result<routes::PasskeyInfo, PasskeyError> {
    let origin = origin_of(&app)?;
    let challenge = api
        .passkey_register_challenge(&ticket)
        .await
        .map_err(PasskeyError::Api)?;
    // (secfix) only this instance's own relying party
    if !routes::rp_matches(&challenge.rp_id, &app, api.base()) {
        return Err(PasskeyError::Device(Failure::Unsupported));
    }
    let options = logic::create_options(&logic_challenge(&challenge))
        .ok_or(PasskeyError::Device(Failure::Failed("challenge".into())))?;
    let sent = challenge.challenge.clone();
    let made = blocking(move || device::make_credential(hwnd, &options, &sent, &origin)).await?;
    let body = logic::register_body(&name, &made.client_data_json, &made.authenticator_data);
    let data = DataPasskeyRegister {
        name,
        client_data_json: body["client_data_json"]
            .as_str()
            .unwrap_or_default()
            .to_owned(),
        authenticator_data: body["authenticator_data"]
            .as_str()
            .unwrap_or_default()
            .to_owned(),
    };
    api.passkey_register(&data).await.map_err(PasskeyError::Api)
}

/// The web's `deviceName()`: "<browser> (<os>)" there; here the app and
/// the system ("Zrzur (Windows)"), else "Passkey".
pub fn device_name() -> String {
    match zrzur_logic::client::session_name::desktop_os_name(std::env::consts::OS) {
        Some(os) => format!("Zrzur ({os})"),
        None => t("Passkey").into_owned(),
    }
}

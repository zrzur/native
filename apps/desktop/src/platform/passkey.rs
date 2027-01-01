//! (lane passkey) The device side of passkeys, what `navigator.credentials`
//! does for the web (`components/client/passkeys.ts`, proposal 0026).
//!
//! Windows: the system's WebAuthn API (`webauthn.dll`,
//! `WebAuthNAuthenticatorGetAssertion` / `MakeCredential`), so Windows Hello
//! (face, fingerprint, PIN), security keys and phone passkeys all work, the
//! same dialog the browsers show. No browser builds the client data here:
//! the app writes it (`zrzur_logic::client::passkeys::client_data_json`)
//! with the instance's origin (`routes_passkey::relying_party`), which the
//! server checks.
//!
//! macOS / Linux: not supported yet, so the app does what the web does where
//! `passkeysSupported()` is false (no passkey link, no passkey rows).
//! TODO(passkey, macOS): `ASAuthorizationPlatformPublicKeyCredentialProvider`
//! (AuthenticationServices; needs the associated-domains entitlement for the
//! rp id). TODO(passkey, Linux): CTAP2 security keys over libfido2.
//!
//! The calls block until the person answers (two minutes at most): run them
//! off the UI thread. Nothing here logs a challenge, a credential id or a
//! signature.

use zrzur_logic::client::passkeys as logic;

/// Why the device gave no passkey.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// The person closed the dialog or it timed out (`PasskeyCancelled`)
    Cancelled,
    /// This device already has a passkey for the account (`PasskeyExists`)
    Exists,
    /// No passkeys on this system
    Unsupported,
    /// Anything else: the system's error name (`NotSupportedError`, …)
    Failed(String),
}

/// What a sign-in ceremony gives back (the web's `PublicKeyCredential` +
/// `AuthenticatorAssertionResponse`).
pub struct Assertion {
    pub raw_id: Vec<u8>,
    pub client_data_json: Vec<u8>,
    pub authenticator_data: Vec<u8>,
    pub signature: Vec<u8>,
}

/// What a new passkey gives back (`clientDataJSON` and
/// `getAuthenticatorData()`, the part the server reads).
pub struct Attestation {
    pub client_data_json: Vec<u8>,
    pub authenticator_data: Vec<u8>,
}

/// A failure from the system's error name, as the web's `cancelledOr`.
fn failure_of(name: &str) -> Failure {
    match logic::cancelled_or(name) {
        Some(logic::PASSKEY_CANCELLED) => Failure::Cancelled,
        Some(logic::PASSKEY_EXISTS) => Failure::Exists,
        _ => Failure::Failed(name.to_owned()),
    }
}

#[cfg(windows)]
mod imp {
    use super::{Assertion, Attestation, Failure, failure_of, logic};
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Networking::WindowsWebServices::*;
    use windows::core::{BOOL, PCWSTR};

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn bytes(ptr: *const u8, len: u32) -> Vec<u8> {
        if ptr.is_null() || len == 0 {
            return Vec::new();
        }
        unsafe { std::slice::from_raw_parts(ptr, len as usize) }.to_vec()
    }

    fn error(e: windows::core::Error) -> Failure {
        let name = unsafe { WebAuthNGetErrorName(e.code()) };
        let name = if name.is_null() {
            String::new()
        } else {
            unsafe { name.to_string() }.unwrap_or_default()
        };
        if name.is_empty() {
            Failure::Failed(format!("{:#010x}", e.code().0))
        } else {
            failure_of(&name)
        }
    }

    pub fn available() -> bool {
        // version 1 came with Windows 10 1903; the dll is part of the system
        unsafe { WebAuthNGetApiVersionNumber() >= WEBAUTHN_API_VERSION_1 }
    }

    fn client_data(json: &mut [u8]) -> WEBAUTHN_CLIENT_DATA {
        WEBAUTHN_CLIENT_DATA {
            dwVersion: WEBAUTHN_CLIENT_DATA_CURRENT_VERSION,
            cbClientDataJSON: json.len() as u32,
            pbClientDataJSON: json.as_mut_ptr(),
            pwszHashAlgId: WEBAUTHN_HASH_ALGORITHM_SHA_256,
        }
    }

    pub fn get_assertion(
        hwnd: isize,
        options: &logic::GetOptions,
        challenge_b64: &str,
        origin: &str,
    ) -> Result<Assertion, Failure> {
        if !available() {
            return Err(Failure::Unsupported);
        }
        let rp = wide(&options.rp_id);
        let mut json = logic::client_data_json("webauthn.get", challenge_b64, origin);
        let data = client_data(&mut json);
        let opts = WEBAUTHN_AUTHENTICATOR_GET_ASSERTION_OPTIONS {
            // version 3 is understood since Windows 10 2004; nothing newer is needed
            dwVersion: WEBAUTHN_AUTHENTICATOR_GET_ASSERTION_OPTIONS_VERSION_3,
            dwTimeoutMilliseconds: options.timeout_ms,
            // no list: the person picks one of the passkeys made for this site
            dwAuthenticatorAttachment: WEBAUTHN_AUTHENTICATOR_ATTACHMENT_ANY,
            dwUserVerificationRequirement: WEBAUTHN_USER_VERIFICATION_REQUIREMENT_REQUIRED,
            ..Default::default()
        };
        let answer = unsafe {
            WebAuthNAuthenticatorGetAssertion(
                HWND(hwnd as _),
                PCWSTR(rp.as_ptr()),
                &data,
                Some(&opts),
            )
        }
        .map_err(error)?;
        if answer.is_null() {
            return Err(Failure::Cancelled);
        }
        let out = unsafe {
            let a = &*answer;
            Assertion {
                raw_id: bytes(a.Credential.pbId, a.Credential.cbId),
                client_data_json: json.clone(),
                authenticator_data: bytes(a.pbAuthenticatorData, a.cbAuthenticatorData),
                signature: bytes(a.pbSignature, a.cbSignature),
            }
        };
        unsafe { WebAuthNFreeAssertion(answer) };
        Ok(out)
    }

    pub fn make_credential(
        hwnd: isize,
        options: &logic::CreateOptions,
        challenge_b64: &str,
        origin: &str,
    ) -> Result<Attestation, Failure> {
        if !available() {
            return Err(Failure::Unsupported);
        }
        let (rp_id, rp_name) = (wide(&options.rp_id), wide(options.rp_name));
        let rp = WEBAUTHN_RP_ENTITY_INFORMATION {
            dwVersion: WEBAUTHN_RP_ENTITY_INFORMATION_CURRENT_VERSION,
            pwszId: PCWSTR(rp_id.as_ptr()),
            pwszName: PCWSTR(rp_name.as_ptr()),
            pwszIcon: PCWSTR::null(),
        };
        let mut user_id = options.user_id.clone();
        let user_name = wide(&options.user_name);
        let user = WEBAUTHN_USER_ENTITY_INFORMATION {
            dwVersion: WEBAUTHN_USER_ENTITY_INFORMATION_CURRENT_VERSION,
            cbId: user_id.len() as u32,
            pbId: user_id.as_mut_ptr(),
            pwszName: PCWSTR(user_name.as_ptr()),
            pwszIcon: PCWSTR::null(),
            pwszDisplayName: PCWSTR(user_name.as_ptr()),
        };
        // only ES256 (the server accepts nothing else)
        let mut algorithms: Vec<WEBAUTHN_COSE_CREDENTIAL_PARAMETER> = options
            .algorithms
            .iter()
            .map(|alg| WEBAUTHN_COSE_CREDENTIAL_PARAMETER {
                dwVersion: WEBAUTHN_COSE_CREDENTIAL_PARAMETER_CURRENT_VERSION,
                pwszCredentialType: WEBAUTHN_CREDENTIAL_TYPE_PUBLIC_KEY,
                lAlg: *alg,
            })
            .collect();
        let params = WEBAUTHN_COSE_CREDENTIAL_PARAMETERS {
            cCredentialParameters: algorithms.len() as u32,
            pCredentialParameters: algorithms.as_mut_ptr(),
        };
        // the account's passkeys: the same device is not added twice
        let mut exclude_ids = options.exclude_credentials.clone();
        let mut exclude: Vec<WEBAUTHN_CREDENTIAL> = exclude_ids
            .iter_mut()
            .map(|id| WEBAUTHN_CREDENTIAL {
                dwVersion: WEBAUTHN_CREDENTIAL_CURRENT_VERSION,
                cbId: id.len() as u32,
                pbId: id.as_mut_ptr(),
                pwszCredentialType: WEBAUTHN_CREDENTIAL_TYPE_PUBLIC_KEY,
            })
            .collect();
        let mut json = logic::client_data_json("webauthn.create", challenge_b64, origin);
        let data = client_data(&mut json);
        let opts = WEBAUTHN_AUTHENTICATOR_MAKE_CREDENTIAL_OPTIONS {
            dwVersion: WEBAUTHN_AUTHENTICATOR_MAKE_CREDENTIAL_OPTIONS_VERSION_3,
            dwTimeoutMilliseconds: options.timeout_ms,
            CredentialList: WEBAUTHN_CREDENTIALS {
                cCredentials: exclude.len() as u32,
                pCredentials: exclude.as_mut_ptr(),
            },
            dwAuthenticatorAttachment: WEBAUTHN_AUTHENTICATOR_ATTACHMENT_ANY,
            // residentKey "required": a passkey that signs in without a name
            bRequireResidentKey: BOOL::from(options.resident_key_required),
            dwUserVerificationRequirement: WEBAUTHN_USER_VERIFICATION_REQUIREMENT_REQUIRED,
            dwAttestationConveyancePreference: WEBAUTHN_ATTESTATION_CONVEYANCE_PREFERENCE_NONE,
            ..Default::default()
        };
        let answer = unsafe {
            WebAuthNAuthenticatorMakeCredential(
                HWND(hwnd as _),
                &rp,
                &user,
                &params,
                &data,
                Some(&opts),
            )
        }
        .map_err(error)?;
        if answer.is_null() {
            return Err(Failure::Cancelled);
        }
        let out = unsafe {
            let a = &*answer;
            Attestation {
                client_data_json: json.clone(),
                authenticator_data: bytes(a.pbAuthenticatorData, a.cbAuthenticatorData),
            }
        };
        unsafe { WebAuthNFreeCredentialAttestation(Some(answer)) };
        Ok(out)
    }
}

#[cfg(not(windows))]
mod imp {
    use super::{Assertion, Attestation, Failure, logic};

    pub fn available() -> bool {
        false
    }

    pub fn get_assertion(
        _: isize,
        _: &logic::GetOptions,
        _: &str,
        _: &str,
    ) -> Result<Assertion, Failure> {
        Err(Failure::Unsupported)
    }

    pub fn make_credential(
        _: isize,
        _: &logic::CreateOptions,
        _: &str,
        _: &str,
    ) -> Result<Attestation, Failure> {
        Err(Failure::Unsupported)
    }
}

/// Whether this system can use passkeys at all (the web's
/// `passkeysSupported()` minus the host check, which the caller makes on
/// the instance's address).
pub fn available() -> bool {
    use std::sync::OnceLock;
    static AVAILABLE: OnceLock<bool> = OnceLock::new();
    *AVAILABLE.get_or_init(imp::available)
}

/// Sign in: the system dialog lets the person pick a passkey for `rp_id`
/// and unlock it. Blocks; `challenge_b64` is the server's challenge as sent.
pub fn get_assertion(
    hwnd: isize,
    options: &logic::GetOptions,
    challenge_b64: &str,
    origin: &str,
) -> Result<Assertion, Failure> {
    imp::get_assertion(hwnd, options, challenge_b64, origin)
}

/// A new passkey for the account in `options`. Blocks.
pub fn make_credential(
    hwnd: isize,
    options: &logic::CreateOptions,
    challenge_b64: &str,
    origin: &str,
) -> Result<Attestation, Failure> {
    imp::make_credential(hwnd, options, challenge_b64, origin)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_errors_read_as_the_web_reads_them() {
        assert_eq!(failure_of("NotAllowedError"), Failure::Cancelled);
        assert_eq!(failure_of("InvalidStateError"), Failure::Exists);
        assert_eq!(
            failure_of("NotSupportedError"),
            Failure::Failed("NotSupportedError".into())
        );
    }
}

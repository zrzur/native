//! Toasts clicked after Zrzur has closed (Windows): the COM activator
//! Windows asks for unpackaged apps. The app id's registry key names this
//! class (`CustomActivator`, see `platform/identity.rs`) and
//! `Software\Classes\CLSID\{..}\LocalServer32` starts this program with
//! `-ToastActivated`; Windows then calls [`Activator`] with the toast's
//! arguments (`open|<channel>`, `reply|<channel>`) and the reply box's
//! text, in this process or in the one it just started. The activation is
//! handed to `toast::deliver`, which keeps it until the window is up.

use std::ffi::c_void;

use windows::Win32::Foundation::CLASS_E_NOAGGREGATION;
use windows::Win32::System::Com::{
    CLSCTX_LOCAL_SERVER, COINIT_MULTITHREADED, CoInitializeEx, CoRegisterClassObject,
    IClassFactory, IClassFactory_Impl, REGCLS_MULTIPLEUSE,
};
use windows::Win32::UI::Notifications::{
    INotificationActivationCallback, INotificationActivationCallback_Impl,
    NOTIFICATION_USER_INPUT_DATA,
};
use windows::core::{BOOL, GUID, IUnknown, Interface as _, PCWSTR, Ref, Result, implement};

/// This app's activator class (its own: the Tauri app has none)
pub const CLSID: GUID = GUID::from_u128(0x6f1d3c2a_8b47_4e5c_9a21_5d7e0b3f9c48);

/// The registry form, `{6F1D3C2A-…}`
pub fn clsid_text() -> String {
    format!("{{{CLSID:?}}}")
}

#[implement(INotificationActivationCallback)]
struct Activator;

impl INotificationActivationCallback_Impl for Activator_Impl {
    fn Activate(
        &self,
        _app: &PCWSTR,
        arguments: &PCWSTR,
        data: *const NOTIFICATION_USER_INPUT_DATA,
        count: u32,
    ) -> Result<()> {
        // SAFETY: Windows passes valid strings and `count` input items
        let arguments = if arguments.is_null() {
            String::new()
        } else {
            unsafe { arguments.to_string() }.unwrap_or_default()
        };
        let mut reply = None;
        if !data.is_null() {
            for item in unsafe { std::slice::from_raw_parts(data, count as usize) } {
                if !item.Key.is_null()
                    && unsafe { item.Key.to_string() }.is_ok_and(|k| k == "reply")
                    && !item.Value.is_null()
                {
                    reply = unsafe { item.Value.to_string() }.ok();
                }
            }
        }
        log::info!("toast activated through COM");
        if let Some(action) = super::toast::parse_arguments(&arguments, reply) {
            super::toast::deliver(action);
        }
        Ok(())
    }
}

#[implement(IClassFactory)]
struct Factory;

impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(
        &self,
        outer: Ref<IUnknown>,
        iid: *const GUID,
        object: *mut *mut c_void,
    ) -> Result<()> {
        if !outer.is_null() {
            return Err(CLASS_E_NOAGGREGATION.into());
        }
        let activator: IUnknown = Activator.into();
        // SAFETY: COM hands a valid interface id and out pointer
        unsafe { activator.query(iid, object).ok() }
    }

    fn LockServer(&self, _lock: BOOL) -> Result<()> {
        Ok(())
    }
}

/// Offers the activator to Windows while the app runs (its own thread, so
/// the window's thread never waits on COM).
pub fn start() {
    let _ = std::thread::Builder::new()
        .name("toast activator".into())
        .spawn(|| {
            // SAFETY: this thread's own COM apartment, kept for the whole run
            unsafe {
                if CoInitializeEx(None, COINIT_MULTITHREADED).is_err() {
                    return;
                }
                let factory: IClassFactory = Factory.into();
                match CoRegisterClassObject(
                    &CLSID,
                    &factory,
                    CLSCTX_LOCAL_SERVER,
                    REGCLS_MULTIPLEUSE,
                ) {
                    Ok(_cookie) => loop {
                        std::thread::park();
                    },
                    Err(e) => log::warn!("toast activator not registered: {e}"),
                }
            }
        });
}

#[cfg(test)]
mod tests {
    #[test]
    fn clsid_in_registry_form() {
        assert_eq!(
            super::clsid_text(),
            "{6F1D3C2A-8B47-4E5C-9A21-5D7E0B3F9C48}"
        );
    }
}

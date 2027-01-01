//! Who this app is to Windows: the AppUserModelID (taskbar grouping, the
//! Start menu shortcut, notifications under "Zrzur" with its icon).
//!
//! The Tauri app is `cc.zrzur.ZrzurDesktop`. The native app keeps its own
//! id (as its own data folder "Zrzur Native"), so both can be installed
//! side by side while the native app is tested; people still see "Zrzur".
//! The installer gives its Start menu shortcut the same id
//! (packaging/windows/installer.nsi).

/// The name people see
pub const NAME: &str = "Zrzur";
/// AppUserModelID; also the installer's uninstall key and the Run value
pub const APP_ID: &str = "cc.zrzur.ZrzurNative";
/// The product version (`ZRZUR_VERSION` at build time, see build.rs)
pub const VERSION: &str = env!("ZRZUR_VERSION");

/// The app icon (512 px), for the notification registration
#[cfg_attr(not(windows), allow(dead_code))]
const ICON_PNG: &[u8] = include_bytes!("../../../../packaging/icons/icon.png");

#[cfg(windows)]
pub(crate) fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Sets the process's app id and makes it known under
/// `HKCU\Software\Classes\AppUserModelId\<id>` (name and icon), which is
/// what toasts need even without a shortcut (a run from the build folder).
#[cfg(windows)]
pub fn register() {
    use windows_sys::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ, RegCloseKey,
        RegCreateKeyExW, RegSetValueExW,
    };
    use windows_sys::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;

    let icon = crate::session::data_dir().join("app-icon.png");
    if std::fs::read(&icon).ok().as_deref() != Some(ICON_PNG) {
        let _ = std::fs::write(&icon, ICON_PNG);
    }
    unsafe {
        let _ = SetCurrentProcessExplicitAppUserModelID(wide(APP_ID).as_ptr());
        let mut key: HKEY = std::ptr::null_mut();
        let path = wide(&format!("Software\\Classes\\AppUserModelId\\{APP_ID}"));
        if RegCreateKeyExW(
            HKEY_CURRENT_USER,
            path.as_ptr(),
            0,
            std::ptr::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            std::ptr::null(),
            &mut key,
            std::ptr::null_mut(),
        ) != 0
        {
            return;
        }
        let set = |name: &str, value: &str| {
            let v = wide(value);
            RegSetValueExW(
                key,
                wide(name).as_ptr(),
                0,
                REG_SZ,
                v.as_ptr() as *const u8,
                (v.len() * 2) as u32,
            );
        };
        set("DisplayName", NAME);
        set("IconUri", &icon.to_string_lossy());
        set("IconBackgroundColor", "FF0D0E16");
        // a toast clicked after Zrzur closed: Windows starts this program
        // and calls its activator (parity/toast_activator.rs)
        let clsid = crate::parity::toast_activator::clsid_text();
        set("CustomActivator", &clsid);
        RegCloseKey(key);
        if let Ok(exe) = std::env::current_exe() {
            let path = wide(&format!("Software\\Classes\\CLSID\\{clsid}\\LocalServer32"));
            let mut server: HKEY = std::ptr::null_mut();
            if RegCreateKeyExW(
                HKEY_CURRENT_USER,
                path.as_ptr(),
                0,
                std::ptr::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_SET_VALUE,
                std::ptr::null(),
                &mut server,
                std::ptr::null_mut(),
            ) == 0
            {
                let v = wide(&format!("\"{}\" -ToastActivated", exe.display()));
                RegSetValueExW(
                    server,
                    std::ptr::null(),
                    0,
                    REG_SZ,
                    v.as_ptr() as *const u8,
                    (v.len() * 2) as u32,
                );
                RegCloseKey(server);
            }
        }
    }
}

#[cfg(not(windows))]
pub fn register() {}

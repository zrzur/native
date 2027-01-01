//! "Open Zrzur when the computer starts" (the Tauri app's autostart): a
//! value under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` that
//! starts this exe with `--autostart` (no update check then, as the Tauri
//! app skips it for `--hidden`). Off unless the person turns it on.
//!
//! For the settings page: `enabled()` for the switch, `set(on)` on change.

/// The argument the system start passes
pub const ARG: &str = "--autostart";

/// Was this process started by the system at login?
pub fn started_at_login() -> bool {
    crate::command_line().has(ARG)
}

#[cfg(windows)]
mod imp {
    use super::super::identity::{APP_ID, wide};
    use windows_sys::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_SZ, RRF_RT_REG_SZ,
        RegCloseKey, RegDeleteValueW, RegGetValueW, RegOpenKeyExW, RegSetValueExW,
    };

    const RUN: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";

    fn command() -> Option<String> {
        let exe = std::env::current_exe().ok()?;
        Some(format!("\"{}\" {}", exe.display(), super::ARG))
    }

    pub fn enabled() -> bool {
        let mut buf = vec![0u16; 1024];
        let mut len = (buf.len() * 2) as u32;
        let ok = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                wide(RUN).as_ptr(),
                wide(APP_ID).as_ptr(),
                RRF_RT_REG_SZ,
                std::ptr::null_mut(),
                buf.as_mut_ptr() as *mut _,
                &mut len,
            )
        } == 0;
        if !ok {
            return false;
        }
        let value = String::from_utf16_lossy(&buf[..(len as usize / 2).saturating_sub(1)]);
        command().is_some_and(|c| c.eq_ignore_ascii_case(&value))
    }

    pub fn set(on: bool) -> bool {
        unsafe {
            let mut key: HKEY = std::ptr::null_mut();
            if RegOpenKeyExW(
                HKEY_CURRENT_USER,
                wide(RUN).as_ptr(),
                0,
                KEY_SET_VALUE | KEY_QUERY_VALUE,
                &mut key,
            ) != 0
            {
                return false;
            }
            let done = if on {
                match command() {
                    Some(c) => {
                        let v = wide(&c);
                        RegSetValueExW(
                            key,
                            wide(APP_ID).as_ptr(),
                            0,
                            REG_SZ,
                            v.as_ptr() as *const u8,
                            (v.len() * 2) as u32,
                        ) == 0
                    }
                    None => false,
                }
            } else {
                let r = RegDeleteValueW(key, wide(APP_ID).as_ptr());
                r == 0 || r == windows_sys::Win32::Foundation::ERROR_FILE_NOT_FOUND
            };
            RegCloseKey(key);
            done
        }
    }
}

/// (lane xplat) Linux: an XDG autostart entry,
/// `~/.config/autostart/<app id>.desktop` (GNOME, KDE, Xfce… all read it)
#[cfg(all(unix, not(target_os = "macos")))]
mod imp {
    use super::super::identity::{APP_ID, NAME};

    fn file() -> Option<std::path::PathBuf> {
        Some(
            dirs::config_dir()?
                .join("autostart")
                .join(format!("{APP_ID}.desktop")),
        )
    }

    /// `Exec=` with the exe quoted as the Desktop Entry spec asks
    fn exec() -> Option<String> {
        let exe = std::env::current_exe().ok()?.to_string_lossy().into_owned();
        let mut q = String::with_capacity(exe.len() + 2);
        for c in exe.chars() {
            if matches!(c, '"' | '`' | '$' | '\\') {
                q.push('\\');
            }
            q.push(c);
        }
        Some(format!("Exec=\"{q}\" {}", super::ARG))
    }

    pub fn enabled() -> bool {
        let (Some(f), Some(e)) = (file(), exec()) else {
            return false;
        };
        std::fs::read_to_string(f).is_ok_and(|t| t.lines().any(|l| l == e))
    }

    pub fn set(on: bool) -> bool {
        let Some(f) = file() else { return false };
        if !on {
            return match std::fs::remove_file(&f) {
                Ok(()) => true,
                Err(e) => e.kind() == std::io::ErrorKind::NotFound,
            };
        }
        let Some(e) = exec() else { return false };
        let text = format!(
            "[Desktop Entry]\nType=Application\nName={NAME}\n{e}\nTerminal=false\nX-GNOME-Autostart-enabled=true\n"
        );
        f.parent()
            .is_some_and(|d| std::fs::create_dir_all(d).is_ok())
            && std::fs::write(&f, text).is_ok()
    }
}

/// (lane xplat) macOS: a per-user LaunchAgent,
/// `~/Library/LaunchAgents/<app id>.plist`, run at login
#[cfg(target_os = "macos")]
mod imp {
    use super::super::identity::APP_ID;

    fn file() -> Option<std::path::PathBuf> {
        Some(
            dirs::home_dir()?
                .join("Library/LaunchAgents")
                .join(format!("{APP_ID}.plist")),
        )
    }

    fn xml(s: &str) -> String {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
    }

    fn exe() -> Option<String> {
        Some(xml(&std::env::current_exe().ok()?.to_string_lossy()))
    }

    pub fn enabled() -> bool {
        let (Some(f), Some(e)) = (file(), exe()) else {
            return false;
        };
        std::fs::read_to_string(f).is_ok_and(|t| t.contains(&format!("<string>{e}</string>")))
    }

    pub fn set(on: bool) -> bool {
        let Some(f) = file() else { return false };
        if !on {
            return match std::fs::remove_file(&f) {
                Ok(()) => true,
                Err(e) => e.kind() == std::io::ErrorKind::NotFound,
            };
        }
        let Some(e) = exe() else { return false };
        let text = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n<dict>\n  <key>Label</key><string>{APP_ID}</string>\n  <key>ProgramArguments</key><array><string>{e}</string><string>{}</string></array>\n  <key>RunAtLoad</key><true/>\n</dict>\n</plist>\n",
            super::ARG
        );
        f.parent()
            .is_some_and(|d| std::fs::create_dir_all(d).is_ok())
            && std::fs::write(&f, text).is_ok()
    }
}

#[cfg(not(any(windows, unix)))]
mod imp {
    pub fn enabled() -> bool {
        false
    }
    pub fn set(_on: bool) -> bool {
        false
    }
}

/// Is the app set to open at login (and pointing at this exe)?
pub fn enabled() -> bool {
    imp::enabled()
}

/// Turns opening at login on or off; `false` when the system refused.
pub fn set(on: bool) -> bool {
    imp::set(on)
}

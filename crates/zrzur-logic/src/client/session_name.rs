//! Port of `components/client/sessionName.ts` and the session-name rule of
//! `Controller.ts` (`login`).
//!
//! The web names a session at sign-in `t("Zrzur for Web ({name} on {os})")`
//! with detect-browser's browser id and OS name; the desktop app puts
//! [`DESKTOP_DEVICE`] in place of the browser, so the sessions list
//! (`settings/user/sessionList.ts` `sessionDevice`) shows "Zrzur Desktop on
//! Windows 10" in the reader's language.
//!
//! Native: name = [`DESKTOP_DEVICE`], os = [`desktop_os_name`] of
//! `std::env::consts::OS`. The app translates [`FRIENDLY_NAME`] with
//! `t_args(FRIENDLY_NAME, [("name", ..), ("os", ..)])` in the language in use.

/// The device id the desktop app puts in its session names at sign-in, in
/// place of a browser ("Zrzur for Web (zrzur-desktop on Windows 10)"); the
/// sessions list shows it as "Zrzur Desktop on Windows"
pub const DESKTOP_DEVICE: &str = "zrzur-desktop";

/// msgid of a session name (`{name}`, `{os}`)
pub const FRIENDLY_NAME: &str = "Zrzur for Web ({name} on {os})";
/// msgid when the browser could not be told
pub const FRIENDLY_NAME_UNKNOWN: &str = "Zrzur for Web (unknown device)";

/// The OS as detect-browser names it (what the web puts in the session
/// name). Windows 10 and 11 are both "Windows 10" there (NT 10.0).
/// `None`: not known (use [`FRIENDLY_NAME_UNKNOWN`]).
pub fn desktop_os_name(target_os: &str) -> Option<&'static str> {
    Some(match target_os {
        "windows" => "Windows 10",
        "macos" => "Mac OS",
        "linux" => "Linux",
        "freebsd" | "openbsd" | "netbsd" => "Linux",
        "android" => "Android OS",
        "ios" => "iOS",
        _ => return None,
    })
}

/// The web's browser id fix-ups before naming the session (`login`):
/// `ios`→`safari`, `fxios`→`firefox`, `crios`→`chrome`, a Mac with touch is
/// `iPadOS`; the desktop app is always [`DESKTOP_DEVICE`].
pub fn session_device(
    browser: &str,
    os: &str,
    max_touch_points: u32,
    is_desktop_app: bool,
) -> (String, String) {
    let mut name = browser.to_owned();
    let mut os = os.to_owned();
    match browser {
        "ios" => name = "safari".into(),
        "fxios" => name = "firefox".into(),
        "crios" => name = "chrome".into(),
        _ if os == "Mac OS" && max_touch_points > 0 => os = "iPadOS".into(),
        _ => {}
    }
    if is_desktop_app {
        name = DESKTOP_DEVICE.into();
    }
    (name, os)
}

/// `browserName` (`sessionList.ts`): a browser id as people write it
fn app_name(id: &str) -> String {
    match id.to_lowercase().as_str() {
        "chrome" | "crios" => "Chrome".into(),
        "chromium" => "Chromium".into(),
        "edge" | "edge-chromium" | "edge-ios" => "Edge".into(),
        "firefox" | "fxios" => "Firefox".into(),
        "safari" | "ios" => "Safari".into(),
        "ios-webview" => "WebView".into(),
        "opera" => "Opera".into(),
        "opera-mini" => "Opera Mini".into(),
        "samsung" => "Samsung Internet".into(),
        "yandexbrowser" => "Yandex".into(),
        "vivaldi" => "Vivaldi".into(),
        "brave" => "Brave".into(),
        "electron" => "Zrzur".into(),
        DESKTOP_DEVICE => "Zrzur Desktop".into(),
        _ => {
            let mut c = id.chars();
            c.next()
                .map(|f| f.to_uppercase().chain(c).collect())
                .unwrap_or_default()
        }
    }
}

/// `sessionDevice` (`sessionList.ts`): the app and the system in a session
/// name made at sign-in ("Zrzur for Web (chrome on Mac OS)"), in whatever
/// language was in use then. `None`: a name the person chose.
pub fn device_of(name: &str) -> Option<(String, String)> {
    if name.encode_utf16().count() > 80 {
        return None;
    }
    let (_, inside) = name.trim().strip_suffix(')')?.rsplit_once('(')?;
    let (id, rest) = inside.split_once(' ')?;
    let (word, os) = rest.split_once(' ')?;
    let os = os.trim();
    let is_id = id.starts_with(|c: char| c.is_ascii_lowercase())
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'));
    if !is_id || word.is_empty() || os.is_empty() || os.contains(')') {
        return None;
    }
    let os = match os {
        "Mac OS" => "macOS",
        "Android OS" => "Android",
        "Chrome OS" => "ChromeOS",
        // 10 and 11 both call themselves NT 10.0: say only what is known
        "Windows 10" => "Windows",
        other => other,
    };
    Some((app_name(id), os.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `sessionList.test.ts`
    #[test]
    fn reads_names_made_at_sign_in() {
        let of = |n: &str| device_of(n).map(|(a, b)| format!("{a}/{b}"));
        assert_eq!(
            of("Zrzur for Web (chrome on Windows 10)").as_deref(),
            Some("Chrome/Windows")
        );
        assert_eq!(
            of("Zrzur f\u{fc}r Web (zrzur-desktop auf Windows 10)").as_deref(),
            Some("Zrzur Desktop/Windows")
        );
        assert_eq!(
            of("Zrzur f\u{fc}r Web (safari auf iOS)").as_deref(),
            Some("Safari/iOS")
        );
        assert_eq!(
            of("\u{632}\u{631}\u{632}\u{648}\u{631} (firefox \u{639}\u{644}\u{649} Mac OS)")
                .as_deref(),
            Some("Firefox/macOS")
        );
        assert_eq!(of("My laptop"), None);
        assert_eq!(of("Work (Office PC)"), None);
        assert_eq!(of("()"), None);
    }

    #[test]
    fn desktop_names() {
        assert_eq!(desktop_os_name("windows"), Some("Windows 10"));
        assert_eq!(desktop_os_name("macos"), Some("Mac OS"));
        assert_eq!(desktop_os_name("haiku"), None);
        assert_eq!(
            session_device("edge-chromium", "Windows 10", 0, true),
            ("zrzur-desktop".into(), "Windows 10".into())
        );
    }

    #[test]
    fn browser_fixups() {
        assert_eq!(session_device("ios", "iOS", 5, false).0, "safari");
        assert_eq!(session_device("crios", "iOS", 5, false).0, "chrome");
        assert_eq!(session_device("safari", "Mac OS", 5, false).1, "iPadOS");
        assert_eq!(session_device("safari", "Mac OS", 0, false).1, "Mac OS");
    }
}

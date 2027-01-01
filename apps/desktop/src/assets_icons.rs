//! (lane icons) The web draws every icon from one set: Hugeicons "Stroke
//! Rounded" (MIT) plus Zrzur's own drawings (`components/ui/icons/hugeicons`,
//! outline lines 1.5 wide). gpui-component's `Icon` and many native views still
//! name Lucide icons (`gpui_kit_assets::IconName`, served as
//! `icons/<lucide-name>.svg`); this table serves the web's drawing for the same
//! meaning in their place, so every icon is the web's, sharp at every scale
//! (GPUI draws `svg()` at the device's own resolution). Names were checked
//! against the web at the same places (`Move up` → caret-up, empty lists →
//! tray, withdraw/undo → arrow-u-up-left, `refresh` → arrow-clockwise, …).
//! Lucide names with no web counterpart (brand logos, the spinner, panel and
//! window glyphs gpui-component uses internally) fall through to Lucide.

/// Lucide file stem → the web's Hugeicons name.
const LUCIDE_TO_WEB: &[(&str, &str)] = &[
    ("activity", "pulse"),
    ("app-window", "app-window"),
    ("archive", "archive"),
    ("arrow-down", "caret-down"),
    ("arrow-left", "arrow-left"),
    ("arrow-right", "arrow-right"),
    ("arrow-up", "caret-up"),
    ("at-sign", "at"),
    ("audio-lines", "waveform"),
    ("audio-waveform", "waveform"),
    ("award", "medal"),
    ("badge", "seal"),
    ("badge-check", "seal-check"),
    ("ban", "prohibit"),
    ("bell", "bell"),
    ("bell-off", "bell-slash"),
    ("bell-ring", "bell-ringing"),
    ("book-open", "books"),
    ("bookmark", "bookmark-simple"),
    ("bot", "robot"),
    ("bug", "bug"),
    ("cake", "cake"),
    ("calendar", "calendar"),
    ("case-sensitive", "text-aa"),
    ("chart-column", "chart-bar"),
    ("check", "check"),
    ("chevron-down", "caret-down"),
    ("chevron-left", "caret-left"),
    ("chevron-right", "caret-right"),
    ("chevron-up", "caret-up"),
    ("chevrons-left", "caret-double-left"),
    ("chevrons-right", "caret-double-right"),
    ("circle", "circle"),
    ("circle-alert", "warning-circle"),
    ("circle-check", "check-circle"),
    ("circle-dot", "radio-button"),
    ("circle-minus", "minus-circle"),
    ("circle-plus", "plus-circle"),
    ("circle-question-mark", "question"),
    ("circle-user", "user-circle"),
    ("circle-x", "x-circle"),
    ("clock", "clock"),
    ("close", "x"),
    ("cloud", "cloud"),
    ("cloud-download", "cloud-arrow-down"),
    ("code", "code"),
    ("columns-2", "split-view"),
    ("compass", "compass"),
    ("copy", "copy"),
    ("cpu", "cpu"),
    ("crown", "crown"),
    ("download", "download-simple"),
    ("ellipsis", "dots-three"),
    ("ellipsis-vertical", "dots-three-vertical"),
    ("external-link", "arrow-square-out"),
    ("eye", "eye"),
    ("eye-off", "eye-slash"),
    ("face-slightly-smiling", "smiley"),
    ("feather", "feather"),
    ("file", "file"),
    ("file-archive", "file"),
    ("file-image", "image"),
    ("file-music", "music-note"),
    ("file-play", "video-camera"),
    ("file-text", "file-text"),
    ("file-user", "file-user"),
    ("film", "gif"),
    ("flag", "flag"),
    ("flask-conical", "flask"),
    ("folder", "folder"),
    ("folder-open", "folder-open"),
    ("folder-plus", "folder-plus"),
    ("funnel", "funnel"),
    ("gamepad", "game-controller"),
    ("gamepad-2", "game-controller"),
    ("gavel", "gavel"),
    ("gift", "gift"),
    ("globe", "globe"),
    ("graduation-cap", "graduation-cap"),
    ("grip-vertical", "dots-six-vertical"),
    ("hammer", "gavel"),
    ("hand", "hand-waving"),
    ("hash", "hash"),
    ("headphone-off", "headphones-slash"),
    ("headphones", "headphones"),
    ("headset", "headset"),
    ("heart", "heart"),
    ("hourglass", "hourglass"),
    ("house", "house"),
    ("id-card", "identification-card"),
    ("id-card-lanyard", "identification-badge"),
    ("image", "image"),
    ("image-plus", "image"),
    ("inbox", "tray"),
    ("info", "info"),
    ("key", "key"),
    ("keyboard", "keyboard"),
    ("languages", "translate"),
    ("layout-grid", "squares-four"),
    ("library", "books"),
    ("link", "link"),
    ("list", "list"),
    ("list-checks", "list-checks"),
    ("list-ordered", "list-numbers"),
    ("lock", "lock-simple"),
    ("lock-keyhole", "lock-simple"),
    ("lock-open", "lock-simple-open"),
    ("log-in", "sign-in"),
    ("log-out", "sign-out"),
    ("mail", "envelope"),
    ("maximize", "arrows-out"),
    ("medal", "medal"),
    ("megaphone", "megaphone"),
    ("message-circle", "chat-circle"),
    ("message-circle-more", "chat-circle-dots"),
    ("message-square-text", "chat-centered-text"),
    ("messages-square", "chats-circle"),
    ("mic", "microphone"),
    ("mic-off", "microphone-slash"),
    ("minimize", "arrows-in"),
    ("minus", "minus"),
    ("monitor", "monitor"),
    ("monitor-up", "monitor-arrow-up"),
    ("moon", "moon"),
    ("move-vertical", "arrows-down-up"),
    ("music", "music-note"),
    ("notebook-pen", "note-pencil"),
    ("octagon-alert", "warning-octagon"),
    ("paintbrush", "paint-brush"),
    ("palette", "palette"),
    ("party-popper", "confetti"),
    ("pause", "pause"),
    ("pencil", "pencil-simple"),
    ("person-standing", "person-arms-spread"),
    ("phone", "phone"),
    ("phone-off", "phone-disconnect"),
    ("pin", "push-pin"),
    ("pin-off", "push-pin"),
    ("play", "play"),
    ("plus", "plus"),
    ("power", "power"),
    ("rectangle-ellipsis", "password"),
    ("refresh-cw", "arrow-clockwise"),
    ("rocket", "rocket-launch"),
    ("rotate-ccw", "arrow-counter-clockwise"),
    ("rotate-ccw-clock", "clock-counter-clockwise"),
    ("rotate-cw", "arrow-clockwise"),
    ("scan-face", "user-focus"),
    ("screen-share", "monitor-arrow-up"),
    ("screen-share-off", "monitor"),
    ("scroll-text", "file-text"),
    ("search", "magnifying-glass"),
    ("send", "paper-plane-tilt"),
    ("settings", "gear-six"),
    ("share-2", "share-network"),
    ("shield", "shield"),
    ("shield-check", "shield-check"),
    ("shopping-bag", "shopping-bag"),
    ("signal", "cell-signal-full"),
    ("signal-high", "cell-signal-full"),
    ("signal-low", "cell-signal-full"),
    ("signal-medium", "cell-signal-full"),
    ("signal-zero", "wifi-slash"),
    ("sliders-horizontal", "sliders-horizontal"),
    ("smartphone", "device-mobile"),
    ("smile", "smiley"),
    ("sort-ascending", "sort-ascending"),
    ("sparkles", "sparkle"),
    ("square", "square"),
    ("square-arrow-out-up-right", "arrow-square-out"),
    ("square-check", "check-square"),
    ("square-plus", "plus-square"),
    ("square-terminal", "terminal"),
    ("star", "star"),
    ("sticker", "sticker"),
    ("store", "storefront"),
    ("sun", "sun"),
    ("sun-moon", "circle-half"),
    ("ticket", "ticket"),
    ("timer", "timer"),
    ("trash", "trash"),
    ("trash-2", "trash"),
    ("triangle-alert", "warning"),
    ("trophy", "trophy"),
    ("tv", "monitor"),
    ("type", "text-t"),
    ("undo-2", "arrow-u-up-left"),
    ("upload", "upload-simple"),
    ("user", "user"),
    ("user-cog", "user-gear"),
    ("user-minus", "user-minus"),
    ("user-pen", "user-edit"),
    ("user-plus", "user-plus"),
    ("users", "users"),
    ("users-round", "users"),
    ("video", "video-camera"),
    ("video-off", "video-camera-slash"),
    ("volume-2", "speaker-high"),
    ("volume-1", "speaker-low"),
    ("volume-x", "speaker-slash"),
    ("webhook", "webhooks-logo"),
    ("wifi", "wifi-high"),
    ("wifi-off", "wifi-slash"),
    ("window-restore", "window-restore"),
    // gpui-component's own glyphs (title bar, dock, sidebar, search, menus,
    // table, otp, diff): the web's drawing for the same job (Titlebar.tsx
    // minus / square / window-restore / x; CommonHeader's sidebar toggle is
    // split-view's job here; github → code as ServiceCards.tsx `ICONS`)
    ("window-minimize", "minus"),
    ("window-maximize", "square"),
    ("window-close", "x"),
    ("panel-left", "split-view"),
    ("panel-left-open", "split-view"),
    ("panel-left-close", "split-view"),
    ("panel-right", "split-view"),
    ("panel-right-open", "split-view"),
    ("panel-right-close", "split-view"),
    ("panel-bottom", "split-view"),
    ("panel-bottom-open", "split-view"),
    ("chevrons-up-down", "arrows-down-up"),
    ("whole-word", "text-aa"),
    ("replace", "arrows-clockwise"),
    ("inspector", "magnifying-glass"),
    ("delete", "x"),
    ("github", "code"),
    ("star-fill", "star"),
    ("sort-descending", "sort-ascending"),
    ("wrench", "wrench"),
    ("x", "x"),
    ("zap", "lightning"),
    ("zoom-in", "magnifying-glass-plus"),
    ("zoom-out", "magnifying-glass-minus"),
];

const SPINNER: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="14" height="14" viewBox="0 0 14 14" fill="none"><path d="{d}" stroke="white" stroke-width="2"/></svg>"##;

const DOT: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24"><circle cx="12" cy="12" r="4" fill="white"/></svg>"##;

/// The web's Hugeicons name for a Lucide file stem, if the web has one.
pub fn web_name(lucide: &str) -> Option<&'static str> {
    LUCIDE_TO_WEB
        .iter()
        .find(|(l, _)| *l == lucide)
        .map(|(_, w)| *w)
}

/// `icons/<lucide>.svg` as the web draws it: the Hugeicons drawing with the
/// web's outline weight (`icon.css`: `.z-icon--outline` stroke 1.5).
pub fn load(path: &str) -> Option<Vec<u8>> {
    // Dialog.tsx `Spinner`: a 14px ring, a 2px border with its inline-end
    // quarter open (the right in LTR, the left in Arabic)
    match path {
        "frame/spinner.svg" => {
            return Some(
                SPINNER
                    .replace("{d}", "M11.243 11.243A6 6 0 1 1 11.243 2.757")
                    .into_bytes(),
            );
        }
        "frame/spinner-rtl.svg" => {
            return Some(
                SPINNER
                    .replace("{d}", "M2.757 11.243A6 6 0 1 0 2.757 2.757")
                    .into_bytes(),
            );
        }
        _ => {}
    }
    let stem = path.strip_prefix("icons/")?.strip_suffix(".svg")?;
    match stem {
        // gpui-component's Spinner / loading buttons: the web's spinner ring
        "loader" | "loader-circle" => return load("frame/spinner.svg"),
        // the OTP field's hidden figure: a dot, as the web's password fields
        // (never an asterisk: no cross shapes)
        "asterisk" => return Some(DOT.as_bytes().to_vec()),
        _ => {}
    }
    let web = web_name(stem)?;
    if web == "robot" {
        // BotIcon.tsx: bots are drawn with the Zrzur mark, never a robot
        return Some(include_bytes!("../assets/frame/mark-white.svg").to_vec());
    }
    let src = crate::ui::kit::icon::drawing(web)?;
    let mut svg = src.replacen("<svg ", "<svg stroke-width=\"1.5\" ", 1);
    // Rating's filled star (`<Icon filled>`: the shape filled)
    if stem == "star-fill" {
        svg = svg.replacen("fill=\"none\"", "fill=\"white\"", 1);
    }
    // descending = ascending turned upside down
    if stem == "sort-descending" {
        if let (Some(open), Some(close)) = (svg.find('>'), svg.rfind("</svg>")) {
            svg.insert_str(close, "</g>");
            svg.insert_str(open + 1, r#"<g transform="matrix(1 0 0 -1 0 24)">"#);
        }
    }
    // `[dir="rtl"]` mirrors send, sign-out, reply, … (kit::icon::mirrored).
    // GPUI keeps the drawn mask per path: after a live switch to or from
    // Arabic these few keep their old side until the next start.
    if crate::ui::kit::icon::mirrored(web) {
        if let (Some(open), Some(close)) = (svg.find('>'), svg.rfind("</svg>")) {
            svg.insert_str(close, "</g>");
            svg.insert_str(open + 1, &format!("<g{}>", crate::ui::kit::icon::FLIP));
        }
    }
    Some(svg.into_bytes())
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_target_is_a_web_drawing() {
        for (l, w) in super::LUCIDE_TO_WEB {
            assert!(crate::ui::kit::icon::exists(w), "{l} -> {w}");
        }
    }
}

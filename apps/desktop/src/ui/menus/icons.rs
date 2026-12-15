//! Every icon of the web's registry (`components/ui/icons/hugeicons`, Hugeicons
//! "Stroke Rounded", MIT, plus Zrzur's own drawings: see the folder's
//! LICENSE.md and ZRZUR-OWN.md), drawn as the web's `<Icon>` draws them:
//! outline lines 1.5 wide, or `filled` (lines 2, shapes filled), in one colour.
//! Legacy Material names (`@revolt/ui/icons/legacy`, `symbolNames`) map
//! through [`legacy`].

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use gpui::{Hsla, Image, ImageFormat, Img, Rgba, Styled, img, px};

const DRAWINGS: &[(&str, &str)] = &[
    ("app-window", include_str!("../../../assets/hugeicons/app-window.svg")),
    ("archive", include_str!("../../../assets/hugeicons/archive.svg")),
    ("arrow-bend-up-left", include_str!("../../../assets/hugeicons/arrow-bend-up-left.svg")),
    ("arrow-bend-up-right", include_str!("../../../assets/hugeicons/arrow-bend-up-right.svg")),
    ("arrow-clockwise", include_str!("../../../assets/hugeicons/arrow-clockwise.svg")),
    ("arrow-counter-clockwise", include_str!("../../../assets/hugeicons/arrow-counter-clockwise.svg")),
    ("arrow-left", include_str!("../../../assets/hugeicons/arrow-left.svg")),
    ("arrow-right", include_str!("../../../assets/hugeicons/arrow-right.svg")),
    ("arrow-square-out", include_str!("../../../assets/hugeicons/arrow-square-out.svg")),
    ("arrow-u-up-left", include_str!("../../../assets/hugeicons/arrow-u-up-left.svg")),
    ("arrow-u-up-right", include_str!("../../../assets/hugeicons/arrow-u-up-right.svg")),
    ("arrow-up-left", include_str!("../../../assets/hugeicons/arrow-up-left.svg")),
    ("arrows-clockwise", include_str!("../../../assets/hugeicons/arrows-clockwise.svg")),
    ("arrows-down-up", include_str!("../../../assets/hugeicons/arrows-down-up.svg")),
    ("arrows-in", include_str!("../../../assets/hugeicons/arrows-in.svg")),
    ("arrows-in-line-vertical", include_str!("../../../assets/hugeicons/arrows-in-line-vertical.svg")),
    ("arrows-left-right", include_str!("../../../assets/hugeicons/arrows-left-right.svg")),
    ("arrows-out", include_str!("../../../assets/hugeicons/arrows-out.svg")),
    ("arrows-out-line-vertical", include_str!("../../../assets/hugeicons/arrows-out-line-vertical.svg")),
    ("at", include_str!("../../../assets/hugeicons/at.svg")),
    ("bell", include_str!("../../../assets/hugeicons/bell.svg")),
    ("bell-ringing", include_str!("../../../assets/hugeicons/bell-ringing.svg")),
    ("bell-slash", include_str!("../../../assets/hugeicons/bell-slash.svg")),
    ("book-check", include_str!("../../../assets/hugeicons/book-check.svg")),
    ("bookmark-simple", include_str!("../../../assets/hugeicons/bookmark-simple.svg")),
    ("books", include_str!("../../../assets/hugeicons/books.svg")),
    ("bracket", include_str!("../../../assets/hugeicons/bracket.svg")),
    ("briefcase", include_str!("../../../assets/hugeicons/briefcase.svg")),
    ("bug", include_str!("../../../assets/hugeicons/bug.svg")),
    ("cake", include_str!("../../../assets/hugeicons/cake.svg")),
    ("calendar", include_str!("../../../assets/hugeicons/calendar.svg")),
    ("caret-double-left", include_str!("../../../assets/hugeicons/caret-double-left.svg")),
    ("caret-double-right", include_str!("../../../assets/hugeicons/caret-double-right.svg")),
    ("caret-down", include_str!("../../../assets/hugeicons/caret-down.svg")),
    ("caret-left", include_str!("../../../assets/hugeicons/caret-left.svg")),
    ("caret-right", include_str!("../../../assets/hugeicons/caret-right.svg")),
    ("caret-up", include_str!("../../../assets/hugeicons/caret-up.svg")),
    ("cell-signal-full", include_str!("../../../assets/hugeicons/cell-signal-full.svg")),
    ("chat-centered-text", include_str!("../../../assets/hugeicons/chat-centered-text.svg")),
    ("chat-circle", include_str!("../../../assets/hugeicons/chat-circle.svg")),
    ("chat-circle-dots", include_str!("../../../assets/hugeicons/chat-circle-dots.svg")),
    ("chats-circle", include_str!("../../../assets/hugeicons/chats-circle.svg")),
    ("check", include_str!("../../../assets/hugeicons/check.svg")),
    ("check-circle", include_str!("../../../assets/hugeicons/check-circle.svg")),
    ("check-square", include_str!("../../../assets/hugeicons/check-square.svg")),
    ("circle", include_str!("../../../assets/hugeicons/circle.svg")),
    ("circle-half", include_str!("../../../assets/hugeicons/circle-half.svg")),
    ("clipboard-check", include_str!("../../../assets/hugeicons/clipboard-check.svg")),
    ("clock", include_str!("../../../assets/hugeicons/clock.svg")),
    ("clock-counter-clockwise", include_str!("../../../assets/hugeicons/clock-counter-clockwise.svg")),
    ("cloud", include_str!("../../../assets/hugeicons/cloud.svg")),
    ("cloud-arrow-down", include_str!("../../../assets/hugeicons/cloud-arrow-down.svg")),
    ("code", include_str!("../../../assets/hugeicons/code.svg")),
    ("coin", include_str!("../../../assets/hugeicons/coin.svg")),
    ("compass", include_str!("../../../assets/hugeicons/compass.svg")),
    ("confetti", include_str!("../../../assets/hugeicons/confetti.svg")),
    ("copy", include_str!("../../../assets/hugeicons/copy.svg")),
    ("cpu", include_str!("../../../assets/hugeicons/cpu.svg")),
    ("crown", include_str!("../../../assets/hugeicons/crown.svg")),
    ("currency-circle-dollar", include_str!("../../../assets/hugeicons/currency-circle-dollar.svg")),
    ("desktop", include_str!("../../../assets/hugeicons/desktop.svg")),
    ("device-mobile", include_str!("../../../assets/hugeicons/device-mobile.svg")),
    ("dots-six", include_str!("../../../assets/hugeicons/dots-six.svg")),
    ("dots-six-vertical", include_str!("../../../assets/hugeicons/dots-six-vertical.svg")),
    ("dots-three", include_str!("../../../assets/hugeicons/dots-three.svg")),
    ("dots-three-vertical", include_str!("../../../assets/hugeicons/dots-three-vertical.svg")),
    ("download-simple", include_str!("../../../assets/hugeicons/download-simple.svg")),
    ("envelope", include_str!("../../../assets/hugeicons/envelope.svg")),
    ("eye", include_str!("../../../assets/hugeicons/eye.svg")),
    ("eye-slash", include_str!("../../../assets/hugeicons/eye-slash.svg")),
    ("feather", include_str!("../../../assets/hugeicons/feather.svg")),
    ("file", include_str!("../../../assets/hugeicons/file.svg")),
    ("file-clock", include_str!("../../../assets/hugeicons/file-clock.svg")),
    ("file-pen", include_str!("../../../assets/hugeicons/file-pen.svg")),
    ("file-text", include_str!("../../../assets/hugeicons/file-text.svg")),
    ("file-user", include_str!("../../../assets/hugeicons/file-user.svg")),
    ("flag", include_str!("../../../assets/hugeicons/flag.svg")),
    ("flask", include_str!("../../../assets/hugeicons/flask.svg")),
    ("floppy-disk", include_str!("../../../assets/hugeicons/floppy-disk.svg")),
    ("folder", include_str!("../../../assets/hugeicons/folder.svg")),
    ("folder-minus", include_str!("../../../assets/hugeicons/folder-minus.svg")),
    ("folder-open", include_str!("../../../assets/hugeicons/folder-open.svg")),
    ("folder-plus", include_str!("../../../assets/hugeicons/folder-plus.svg")),
    ("funnel", include_str!("../../../assets/hugeicons/funnel.svg")),
    ("game-controller", include_str!("../../../assets/hugeicons/game-controller.svg")),
    ("gavel", include_str!("../../../assets/hugeicons/gavel.svg")),
    ("gear-six", include_str!("../../../assets/hugeicons/gear-six.svg")),
    ("gif", include_str!("../../../assets/hugeicons/gif.svg")),
    ("gift", include_str!("../../../assets/hugeicons/gift.svg")),
    ("globe", include_str!("../../../assets/hugeicons/globe.svg")),
    ("graduation-cap", include_str!("../../../assets/hugeicons/graduation-cap.svg")),
    ("grid-nine", include_str!("../../../assets/hugeicons/grid-nine.svg")),
    ("hand-waving", include_str!("../../../assets/hugeicons/hand-waving.svg")),
    ("hash", include_str!("../../../assets/hugeicons/hash.svg")),
    ("headphones", include_str!("../../../assets/hugeicons/headphones.svg")),
    ("headphones-slash", include_str!("../../../assets/hugeicons/headphones-slash.svg")),
    ("headset", include_str!("../../../assets/hugeicons/headset.svg")),
    ("heart", include_str!("../../../assets/hugeicons/heart.svg")),
    ("hourglass", include_str!("../../../assets/hugeicons/hourglass.svg")),
    ("house", include_str!("../../../assets/hugeicons/house.svg")),
    ("identification-badge", include_str!("../../../assets/hugeicons/identification-badge.svg")),
    ("identification-card", include_str!("../../../assets/hugeicons/identification-card.svg")),
    ("image", include_str!("../../../assets/hugeicons/image.svg")),
    ("inbox-check", include_str!("../../../assets/hugeicons/inbox-check.svg")),
    ("info", include_str!("../../../assets/hugeicons/info.svg")),
    ("key", include_str!("../../../assets/hugeicons/key.svg")),
    ("keyboard", include_str!("../../../assets/hugeicons/keyboard.svg")),
    ("leaf", include_str!("../../../assets/hugeicons/leaf.svg")),
    ("lightning", include_str!("../../../assets/hugeicons/lightning.svg")),
    ("link", include_str!("../../../assets/hugeicons/link.svg")),
    ("list", include_str!("../../../assets/hugeicons/list.svg")),
    ("list-bullets", include_str!("../../../assets/hugeicons/list-bullets.svg")),
    ("list-checks", include_str!("../../../assets/hugeicons/list-checks.svg")),
    ("list-numbers", include_str!("../../../assets/hugeicons/list-numbers.svg")),
    ("lock-simple", include_str!("../../../assets/hugeicons/lock-simple.svg")),
    ("lock-simple-open", include_str!("../../../assets/hugeicons/lock-simple-open.svg")),
    ("magnifying-glass", include_str!("../../../assets/hugeicons/magnifying-glass.svg")),
    ("magnifying-glass-minus", include_str!("../../../assets/hugeicons/magnifying-glass-minus.svg")),
    ("magnifying-glass-plus", include_str!("../../../assets/hugeicons/magnifying-glass-plus.svg")),
    ("medal", include_str!("../../../assets/hugeicons/medal.svg")),
    ("megaphone", include_str!("../../../assets/hugeicons/megaphone.svg")),
    ("microphone", include_str!("../../../assets/hugeicons/microphone.svg")),
    ("microphone-slash", include_str!("../../../assets/hugeicons/microphone-slash.svg")),
    ("minus", include_str!("../../../assets/hugeicons/minus.svg")),
    ("minus-circle", include_str!("../../../assets/hugeicons/minus-circle.svg")),
    ("monitor", include_str!("../../../assets/hugeicons/monitor.svg")),
    ("monitor-arrow-up", include_str!("../../../assets/hugeicons/monitor-arrow-up.svg")),
    ("moon", include_str!("../../../assets/hugeicons/moon.svg")),
    ("music-note", include_str!("../../../assets/hugeicons/music-note.svg")),
    ("note-pencil", include_str!("../../../assets/hugeicons/note-pencil.svg")),
    ("notebook", include_str!("../../../assets/hugeicons/notebook.svg")),
    ("paint-brush", include_str!("../../../assets/hugeicons/paint-brush.svg")),
    ("palette", include_str!("../../../assets/hugeicons/palette.svg")),
    ("paper-plane-tilt", include_str!("../../../assets/hugeicons/paper-plane-tilt.svg")),
    ("paperclip", include_str!("../../../assets/hugeicons/paperclip.svg")),
    ("password", include_str!("../../../assets/hugeicons/password.svg")),
    ("pause", include_str!("../../../assets/hugeicons/pause.svg")),
    ("pencil-simple", include_str!("../../../assets/hugeicons/pencil-simple.svg")),
    ("person-arms-spread", include_str!("../../../assets/hugeicons/person-arms-spread.svg")),
    ("phone", include_str!("../../../assets/hugeicons/phone.svg")),
    ("phone-disconnect", include_str!("../../../assets/hugeicons/phone-disconnect.svg")),
    ("play", include_str!("../../../assets/hugeicons/play.svg")),
    ("plus", include_str!("../../../assets/hugeicons/plus.svg")),
    ("plus-circle", include_str!("../../../assets/hugeicons/plus-circle.svg")),
    ("plus-square", include_str!("../../../assets/hugeicons/plus-square.svg")),
    ("poll", include_str!("../../../assets/hugeicons/poll.svg")),
    ("power", include_str!("../../../assets/hugeicons/power.svg")),
    ("prohibit", include_str!("../../../assets/hugeicons/prohibit.svg")),
    ("pulse", include_str!("../../../assets/hugeicons/pulse.svg")),
    ("push-pin", include_str!("../../../assets/hugeicons/push-pin.svg")),
    ("question", include_str!("../../../assets/hugeicons/question.svg")),
    ("quotes", include_str!("../../../assets/hugeicons/quotes.svg")),
    ("radio-button", include_str!("../../../assets/hugeicons/radio-button.svg")),
    ("robot", include_str!("../../../assets/hugeicons/robot.svg")),
    ("rocket-launch", include_str!("../../../assets/hugeicons/rocket-launch.svg")),
    ("screencast", include_str!("../../../assets/hugeicons/screencast.svg")),
    ("seal", include_str!("../../../assets/hugeicons/seal.svg")),
    ("seal-check", include_str!("../../../assets/hugeicons/seal-check.svg")),
    ("shapes", include_str!("../../../assets/hugeicons/shapes.svg")),
    ("share-network", include_str!("../../../assets/hugeicons/share-network.svg")),
    ("shield", include_str!("../../../assets/hugeicons/shield.svg")),
    ("shield-check", include_str!("../../../assets/hugeicons/shield-check.svg")),
    ("shopping-bag", include_str!("../../../assets/hugeicons/shopping-bag.svg")),
    ("sign-in", include_str!("../../../assets/hugeicons/sign-in.svg")),
    ("sign-out", include_str!("../../../assets/hugeicons/sign-out.svg")),
    ("sliders-horizontal", include_str!("../../../assets/hugeicons/sliders-horizontal.svg")),
    ("smiley", include_str!("../../../assets/hugeicons/smiley.svg")),
    ("sort-ascending", include_str!("../../../assets/hugeicons/sort-ascending.svg")),
    ("sparkle", include_str!("../../../assets/hugeicons/sparkle.svg")),
    ("speaker-high", include_str!("../../../assets/hugeicons/speaker-high.svg")),
    ("speaker-low", include_str!("../../../assets/hugeicons/speaker-low.svg")),
    ("speaker-plus", include_str!("../../../assets/hugeicons/speaker-plus.svg")),
    ("speaker-slash", include_str!("../../../assets/hugeicons/speaker-slash.svg")),
    ("split-view", include_str!("../../../assets/hugeicons/split-view.svg")),
    ("sprout", include_str!("../../../assets/hugeicons/sprout.svg")),
    ("square", include_str!("../../../assets/hugeicons/square.svg")),
    ("squares-four", include_str!("../../../assets/hugeicons/squares-four.svg")),
    ("star", include_str!("../../../assets/hugeicons/star.svg")),
    ("sticker", include_str!("../../../assets/hugeicons/sticker.svg")),
    ("stop", include_str!("../../../assets/hugeicons/stop.svg")),
    ("storefront", include_str!("../../../assets/hugeicons/storefront.svg")),
    ("sun", include_str!("../../../assets/hugeicons/sun.svg")),
    ("terminal", include_str!("../../../assets/hugeicons/terminal.svg")),
    ("text-aa", include_str!("../../../assets/hugeicons/text-aa.svg")),
    ("text-b", include_str!("../../../assets/hugeicons/text-b.svg")),
    ("text-italic", include_str!("../../../assets/hugeicons/text-italic.svg")),
    ("text-strikethrough", include_str!("../../../assets/hugeicons/text-strikethrough.svg")),
    ("text-t", include_str!("../../../assets/hugeicons/text-t.svg")),
    ("text-underline", include_str!("../../../assets/hugeicons/text-underline.svg")),
    ("ticket", include_str!("../../../assets/hugeicons/ticket.svg")),
    ("timer", include_str!("../../../assets/hugeicons/timer.svg")),
    ("translate", include_str!("../../../assets/hugeicons/translate.svg")),
    ("trash", include_str!("../../../assets/hugeicons/trash.svg")),
    ("tray", include_str!("../../../assets/hugeicons/tray.svg")),
    ("trophy", include_str!("../../../assets/hugeicons/trophy.svg")),
    ("upload-simple", include_str!("../../../assets/hugeicons/upload-simple.svg")),
    ("user", include_str!("../../../assets/hugeicons/user.svg")),
    ("user-circle", include_str!("../../../assets/hugeicons/user-circle.svg")),
    ("user-edit", include_str!("../../../assets/hugeicons/user-edit.svg")),
    ("user-focus", include_str!("../../../assets/hugeicons/user-focus.svg")),
    ("user-gear", include_str!("../../../assets/hugeicons/user-gear.svg")),
    ("user-minus", include_str!("../../../assets/hugeicons/user-minus.svg")),
    ("user-plus", include_str!("../../../assets/hugeicons/user-plus.svg")),
    ("users", include_str!("../../../assets/hugeicons/users.svg")),
    ("users-three", include_str!("../../../assets/hugeicons/users-three.svg")),
    ("video-camera", include_str!("../../../assets/hugeicons/video-camera.svg")),
    ("video-camera-slash", include_str!("../../../assets/hugeicons/video-camera-slash.svg")),
    ("warning", include_str!("../../../assets/hugeicons/warning.svg")),
    ("warning-circle", include_str!("../../../assets/hugeicons/warning-circle.svg")),
    ("warning-octagon", include_str!("../../../assets/hugeicons/warning-octagon.svg")),
    ("waveform", include_str!("../../../assets/hugeicons/waveform.svg")),
    ("webhooks-logo", include_str!("../../../assets/hugeicons/webhooks-logo.svg")),
    ("wifi-high", include_str!("../../../assets/hugeicons/wifi-high.svg")),
    ("wifi-slash", include_str!("../../../assets/hugeicons/wifi-slash.svg")),
    ("window-restore", include_str!("../../../assets/hugeicons/window-restore.svg")),
    ("wrench", include_str!("../../../assets/hugeicons/wrench.svg")),
    ("x", include_str!("../../../assets/hugeicons/x.svg")),
    ("x-circle", include_str!("../../../assets/hugeicons/x-circle.svg")),
];

/// The Hugeicons name behind a legacy Material name (`legacy.tsx`, else
/// `registry.ts` `symbolNames`); a Hugeicons name passes through.
pub fn legacy(name: &str) -> &str {
    match name {
        "mark_chat_read" => "chat-circle",
        "person_add" | "person_add_alt" => "user-plus",
        "settings" => "gear-six",
        "logout" => "sign-out",
        "report" => "warning-octagon",
        "badge" => "identification-badge",
        "folder" => "folder",
        "info" => "info",
        "do_not_disturb_on" | "do_not_disturb_off" => "minus-circle",
        "notification_settings" => "bell",
        "radio_button_checked" => "radio-button",
        "radio_button_unchecked" => "circle",
        "alternate_email" => "at",
        "notifications_active" => "bell-ringing",
        "notifications_off" => "bell-slash",
        "campaign" => "megaphone",
        "create_new_folder" => "folder-plus",
        "folder_off" => "folder-minus",
        "delete" | "delete_sweep" => "trash",
        "group_add" => "users-three",
        "library_add" => "plus-square",
        "open_in_new" => "arrow-square-out",
        "drive_file_rename_outline" | "edit" => "pencil-simple",
        "close" => "x",
        "cancel" => "x-circle",
        "content_copy" => "copy",
        "refresh" => "arrow-clockwise",
        "download" => "download-simple",
        "emoji_emotions" | "sentiment_content" => "smiley",
        "forward" => "arrow-bend-up-right",
        "mark_chat_unread" => "chat-circle-dots",
        "pin_invoke" | "push_pin" => "push-pin",
        "reply" => "arrow-bend-up-left",
        "apps" => "squares-four",
        "check_box" => "check-square",
        "check_box_outline_blank" => "square",
        "account_circle" => "user-circle",
        "chat" => "chat-circle",
        "assignment_ind" => "shield-check",
        "person_remove" => "user-minus",
        "schedule" => "clock",
        "timer_off" => "timer",
        "visibility" => "eye",
        "visibility_off" => "eye-slash",
        "block" => "prohibit",
        "add_circle_outline" => "plus-circle",
        "mic_off" => "microphone-slash",
        other => other,
    }
}

thread_local! {
    static CACHE: RefCell<HashMap<String, Arc<Image>>> = RefCell::new(HashMap::new());
}

fn hex(c: Hsla) -> (String, f32) {
    let c: Rgba = c.into();
    let b = |v: f32| (v.clamp(0., 1.) * 255.).round() as u8;
    (format!("#{:02x}{:02x}{:02x}", b(c.r), b(c.g), b(c.b)), c.a)
}

fn inner(svg: &str) -> &str {
    let start = svg.find("<svg").and_then(|i| svg[i..].find('>').map(|j| i + j + 1)).unwrap_or(0);
    let end = svg.rfind("</svg>").unwrap_or(svg.len());
    &svg[start..end]
}

/// Whether the registry has this drawing.
pub fn exists(name: &str) -> bool {
    DRAWINGS.iter().any(|(n, _)| *n == legacy(name))
}

/// The drawing as a picture (cached per name, size, colour and style).
pub fn picture(name: &str, size: f32, color: Hsla, filled: bool) -> Arc<Image> {
    let name = legacy(name);
    let (color, alpha) = hex(color);
    let key = format!("{name}|{size}|{color}|{alpha}|{filled}");
    CACHE.with(|c| {
        c.borrow_mut()
            .entry(key)
            .or_insert_with(|| {
                let drawing = DRAWINGS.iter().find(|(n, _)| *n == name).map(|(_, s)| *s).unwrap_or("<svg></svg>");
                let body = inner(drawing).replace("currentColor", &color);
                let stroke = if filled { 2.0 } else { 1.5 };
                let body = if filled {
                    body.replace("class=\"z-shape\"", &format!("class=\"z-shape\" fill=\"{color}\""))
                } else {
                    body
                };
                // at its own size: GPUI draws SVG pictures at 2x (smooth edges)
                let s = size; // GPUI draws an SVG picture at 2x its own size already
                let svg = format!(
                    r#"<svg xmlns="http://www.w3.org/2000/svg" width="{s}" height="{s}" viewBox="0 0 24 24" fill="none" opacity="{alpha}"><g stroke-width="{stroke}">{body}</g></svg>"#
                );
                Arc::new(Image::from_bytes(ImageFormat::Svg, svg.into_bytes()))
            })
            .clone()
    })
}

/// An outline icon (`<Icon name size>`), `size` px, in `color`.
pub fn icon(name: &str, size: f32, color: Hsla) -> Img {
    img(picture(name, size, color, false)).size(px(size)).flex_none()
}

/// A filled icon (`<Icon filled>`, `<Symbol fill>`).
pub fn filled(name: &str, size: f32, color: Hsla) -> Img {
    img(picture(name, size, color, true)).size(px(size)).flex_none()
}

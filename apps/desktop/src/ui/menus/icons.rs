//! Every icon of the web's registry (`components/ui/icons/hugeicons`, Hugeicons
//! "Stroke Rounded", MIT, plus Zrzur's own drawings: see the folder's
//! LICENSE.md and ZRZUR-OWN.md), drawn as the web's `<Icon>` draws them:
//! outline lines 1.5 wide, or `filled` (lines 2, shapes filled), in one colour.
//! Legacy Material names (`@revolt/ui/icons/legacy`, `symbolNames`) map
//! through [`legacy`].

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use gpui::{Hsla, Image, ImageFormat, Img, Styled, img, px};

// (2026-12-18) the drawings are the kit's registry (zrzur_ui_kit::icon),
// read from the same assets/hugeicons files; this file keeps the old names
// and the app's outline/filled picture.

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
        // (lane icons) the rest of `registry.ts` `symbolNames`
        "cancel_presentation" => "monitor",
        "web_asset" => "desktop",
        "groups_2" => "users-three",
        "spellcheck" => "text-aa",
        "speed" => "lightning",
        "no_sound" => "speaker-slash",
        "home" => "house",
        "group" => "users",
        "groups" => "users-three",
        "search" => "magnifying-glass",
        "notifications" => "bell",
        "person" => "user",
        "person_add_alt_1" => "user-plus",
        "edit_note" => "note-pencil",
        "pin" => "push-pin",
        "mic" => "microphone",
        "headset_off" => "headphones-slash",
        "headset_mic" => "headset",
        "volume_up" => "speaker-high",
        "volume_off" => "speaker-slash",
        "speaker" => "speaker-high",
        "call" => "phone",
        "call_end" => "phone-disconnect",
        "camera_video" => "video-camera",
        "videocam" => "video-camera",
        "videocam_off" => "video-camera-slash",
        "screen_share" => "monitor-arrow-up",
        "stop_screen_share" => "monitor",
        "attach_file" => "paperclip",
        "attachment" => "paperclip",
        "upload" => "upload-simple",
        "mood" => "smiley",
        "face" => "user-edit",
        "add_reaction" => "smiley",
        "send" => "paper-plane-tilt",
        "tag" => "hash",
        "chat_bubble" => "chat-circle",
        "forum" => "chats-circle",
        "voice_chat" => "waveform",
        "add" => "plus",
        "add_circle" => "plus-circle",
        "add_box" => "plus-square",
        "remove" => "minus",
        "check_circle" => "check-circle",
        "done" => "check",
        "arrow_back" => "arrow-left",
        "arrow_forward" => "arrow-right",
        "arrow_top_left" => "arrow-up-left",
        "keyboard_arrow_down" => "caret-down",
        "keyboard_arrow_up" => "caret-up",
        "expand_more" => "caret-down",
        "expand_less" => "caret-up",
        "chevron_right" => "caret-right",
        "chevron_left" => "caret-left",
        "more_horiz" => "dots-three",
        "more_vert" => "dots-three-vertical",
        "unfold_more" => "arrows-out-line-vertical",
        "unfold_less" => "arrows-in-line-vertical",
        "fullscreen" => "arrows-out",
        "fullscreen_exit" => "arrows-in",
        "close_fullscreen" => "arrows-in",
        "open_in_full" => "arrows-out",
        "note_stack" => "notebook",
        "description" => "file-text",
        "all_inbox" => "tray",
        "explore" => "compass",
        "public" => "globe",
        "language" => "globe",
        "admin_panel_settings" => "shield-check",
        "security" => "shield-check",
        "lock" => "lock-simple",
        "lock_open" => "lock-simple-open",
        "error" => "warning-circle",
        "schedule_send" => "clock",
        "hourglass_empty" => "hourglass",
        "contact_page" => "identification-card",
        "mail" => "envelope",
        "email" => "envelope",
        "desktop_windows" => "desktop",
        "grid_3x3" => "grid-nine",
        "view_list" => "list",
        "menu" => "list",
        "exit_to_app" => "sign-out",
        "login" => "sign-in",
        "sync" => "arrows-clockwise",
        "help" => "question",
        "help_outline" => "question",
        "zoom_in" => "magnifying-glass-plus",
        "zoom_out" => "magnifying-glass-minus",
        "waving_hand" => "hand-waving",
        "spa" => "sprout",
        "brightness_alert" => "seal-check",
        "page_info" => "sliders-horizontal",
        "webhook" => "webhooks-logo",
        "folder_open" => "folder-open",
        "favorite" => "heart",
        "favorite_border" => "heart",
        "bookmark" => "bookmark-simple",
        "volume_down" => "speaker-low",
        "tune" => "sliders-horizontal",
        "filter_list" => "funnel",
        "save" => "floppy-disk",
        "cloud_download" => "cloud-arrow-down",
        "history" => "clock-counter-clockwise",
        "play_arrow" => "play",
        "replay" => "arrow-counter-clockwise",
        "verified" => "seal-check",
        "verified_user" => "shield-check",
        "person_off" => "user-minus",
        "person_outline" => "user",
        "manage_accounts" => "user-gear",
        "manage_search" => "magnifying-glass",
        "person_search" => "user-focus",
        "sentiment_satisfied" => "smiley",
        "format_bold" => "text-b",
        "format_italic" => "text-italic",
        "format_underlined" => "text-underline",
        "format_quote" => "quotes",
        "arrow_drop_down" => "caret-down",
        "arrow_drop_up" => "caret-up",
        "keyboard_arrow_right" => "caret-right",
        "keyboard_arrow_left" => "caret-left",
        "expand" => "arrows-out",
        "bug_report" => "bug",
        "paid" => "currency-circle-dollar",
        "science" => "flask",
        "construction" => "wrench",
        "build" => "wrench",
        "remove_circle" => "minus-circle",
        "remove_circle_outline" => "minus-circle",
        "music_note" => "music-note",
        "audiotrack" => "music-note",
        "insert_drive_file" => "file",
        "insert_photo" => "image",
        "smartphone" => "device-mobile",
        "phone_android" => "device-mobile",
        "wifi" => "wifi-high",
        "wifi_off" => "wifi-slash",
        "signal_cellular_alt" => "cell-signal-full",
        "bolt" => "lightning",
        "flash_on" => "lightning",
        "auto_awesome" => "sparkle",
        "rocket_launch" => "rocket-launch",
        "store" => "storefront",
        "shopping_bag" => "shopping-bag",
        "inventory_2" => "archive",
        "new_releases" => "seal",
        "redeem" => "gift",
        "celebration" => "confetti",
        "sports_esports" => "game-controller",
        "list_alt" => "list-checks",
        "format_list_bulleted" => "list-bullets",
        "format_list_numbered" => "list-numbers",
        "format_strikethrough" => "text-strikethrough",
        "text_fields" => "text-t",
        "text_format" => "text-t",
        "format_size" => "text-aa",
        "accessibility" => "person-arms-spread",
        "accessibility_new" => "person-arms-spread",
        "dark_mode" => "moon",
        "light_mode" => "sun",
        "contrast" => "circle-half",
        "sort" => "sort-ascending",
        "swap_vert" => "arrows-down-up",
        "drag_indicator" => "dots-six-vertical",
        "drag_handle" => "dots-six",
        "dashboard" => "squares-four",
        "space_dashboard" => "squares-four",
        "undo" => "arrow-u-up-left",
        "redo" => "arrow-u-up-right",
        "collapse_content" => "arrows-in",
        "expand_content" => "arrows-out",
        "minimize" => "minus",
        "library_books" => "books",
        "smart_toy" => "robot",
        "token" => "coin",
        "star_outline" => "star",
        "calendar_month" => "calendar",
        "mark_unread_chat_alt" => "chat-circle-dots",
        "brush" => "paint-brush",
        "memory" => "cpu",
        "rate_review" => "chat-centered-text",
        "workspace_premium" => "medal",
        "share" => "share-network",
        "people" => "users",
        "policy" => "shield-check",
        "first_page" => "caret-double-left",
        "last_page" => "caret-double-right",
        "video_call" => "video-camera",
        "settings-fill" => "gear-six",
        "radio_button_checked-fill" => "radio-button",
        other => other,
    }
}

thread_local! {
    static CACHE: RefCell<HashMap<String, Arc<Image>>> = RefCell::new(HashMap::new());
}

use crate::theme::tokens::css_hex_alpha as hex; // (lane infra)

fn inner(svg: &str) -> &str {
    let start = svg
        .find("<svg")
        .and_then(|i| svg[i..].find('>').map(|j| i + j + 1))
        .unwrap_or(0);
    let end = svg.rfind("</svg>").unwrap_or(svg.len());
    &svg[start..end]
}

/// Whether the registry has this drawing.
pub fn exists(name: &str) -> bool {
    crate::ui::kit::icon::exists(legacy(name))
}

/// The drawing as a picture (cached per name, size, colour and style).
pub fn picture(name: &str, size: f32, color: Hsla, filled: bool) -> Arc<Image> {
    let name = legacy(name);
    let (color, alpha) = hex(color);
    let flip = crate::ui::kit::icon::mirrored(name);
    let key = format!("{name}|{size}|{color}|{alpha}|{filled}|{flip}");
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        crate::ui::kit::icon::room(&mut c);
        c.entry(key)
            .or_insert_with(|| {
                let drawing = crate::ui::kit::icon::drawing(name).unwrap_or("<svg></svg>");
                let body = inner(drawing).replace("currentColor", &color);
                let stroke = if filled { 2.0 } else { 1.5 };
                let body = if filled {
                    body.replace("class=\"z-shape\"", &format!("class=\"z-shape\" fill=\"{color}\""))
                } else {
                    body
                };
                // at its own size: GPUI draws SVG pictures at 2x (smooth edges)
                let s = size; // GPUI draws an SVG picture at 2x its own size already
                let body = if name == "plus" { crate::ui::kit::icon::plus(s, &color) } else { body };
                let svg = format!(
                    r#"<svg xmlns="http://www.w3.org/2000/svg" width="{s}" height="{s}" viewBox="0 0 24 24" fill="none" opacity="{alpha}"><g stroke-width="{stroke}"{}>{body}</g></svg>"#,
                    if flip { crate::ui::kit::icon::FLIP } else { "" }
                );
                Arc::new(Image::from_bytes(ImageFormat::Svg, svg.into_bytes()))
            })
            .clone()
    })
}

/// An outline icon (`<Icon name size>`), `size` px, in `color`.
pub fn icon(name: &str, size: f32, color: Hsla) -> Img {
    img(picture(name, size, color, false))
        .size(px(size))
        .flex_none()
}

/// A filled icon (`<Icon filled>`, `<Symbol fill>`).
pub fn filled(name: &str, size: f32, color: Hsla) -> Img {
    img(picture(name, size, color, true))
        .size(px(size))
        .flex_none()
}

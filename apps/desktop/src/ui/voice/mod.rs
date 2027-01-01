//! The call views, ported from the web's `features/voice/**`:
//!
//! - [`tile`]: `callCard/ParticipantTile.tsx`, `VoiceStatefulUserIcons.tsx`
//! - [`room`]: `callCard/VoiceCallCardActiveRoom.tsx` (the grid, the focus
//!   and its strip `CallFocus.tsx`, `VoiceCallCardStatus.tsx`,
//!   `WeakNetworkSign.tsx`, full screen)
//! - [`screen`]: `modals/ScreenSharePicker.tsx` (what to share)
//! - [`ringing`]: `ringing/CallRinging.tsx` (incoming call cards, ringtone)
//! - [`dm_call`]: `dmCall/DmCallGate.tsx`, `DmCallStage.tsx`,
//!   `DmCallRoom.tsx` (a call in a direct message or group)
//! - [`soundboard`]: `soundboard/SoundboardPicker.tsx`
//!
//! `ui::voice_channel` is the page of a voice channel (`VoiceChannel.tsx`).

pub mod connection;
pub mod dm_call;
pub mod float;
pub mod preview;
pub mod reactions;
pub mod ringing;
pub mod room;
pub mod screen;
pub mod soundboard;
pub mod stage;
pub mod still;
pub mod streamer;
pub mod tile;
pub mod views;

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use gpui::{Hsla, Image, ImageFormat, Img, Rgba, Styled, img, px};

/// The web's own icons (`components/ui/icons/hugeicons`), the ones the
/// call views use
const DRAWINGS: &[(&str, &str)] = &[
    (
        "activities",
        include_str!("../../../assets/hugeicons/activities.svg"),
    ),
    (
        "arrow-left",
        include_str!("../../../assets/hugeicons/arrow-left.svg"),
    ),
    (
        "arrow-right",
        include_str!("../../../assets/hugeicons/arrow-right.svg"),
    ),
    (
        "arrows-in",
        include_str!("../../../assets/hugeicons/arrows-in.svg"),
    ),
    (
        "speaker-plus",
        include_str!("../../../assets/hugeicons/speaker-plus.svg"),
    ),
    (
        "arrows-out",
        include_str!("../../../assets/hugeicons/arrows-out.svg"),
    ),
    (
        "caret-down",
        include_str!("../../../assets/hugeicons/caret-down.svg"),
    ),
    (
        "caret-up",
        include_str!("../../../assets/hugeicons/caret-up.svg"),
    ),
    (
        "chat-circle",
        include_str!("../../../assets/hugeicons/chat-circle.svg"),
    ),
    ("check", include_str!("../../../assets/hugeicons/check.svg")),
    (
        "game-controller",
        include_str!("../../../assets/hugeicons/game-controller.svg"),
    ),
    (
        "headphones-slash",
        include_str!("../../../assets/hugeicons/headphones-slash.svg"),
    ),
    (
        "lock-simple",
        include_str!("../../../assets/hugeicons/lock-simple.svg"),
    ),
    (
        "lock-simple-open",
        include_str!("../../../assets/hugeicons/lock-simple-open.svg"),
    ),
    (
        "microphone",
        include_str!("../../../assets/hugeicons/microphone.svg"),
    ),
    (
        "microphone-slash",
        include_str!("../../../assets/hugeicons/microphone-slash.svg"),
    ),
    (
        "monitor",
        include_str!("../../../assets/hugeicons/monitor.svg"),
    ),
    (
        "monitor-arrow-up",
        include_str!("../../../assets/hugeicons/monitor-arrow-up.svg"),
    ),
    (
        "music-note",
        include_str!("../../../assets/hugeicons/music-note.svg"),
    ),
    ("phone", include_str!("../../../assets/hugeicons/phone.svg")),
    (
        "phone-disconnect",
        include_str!("../../../assets/hugeicons/phone-disconnect.svg"),
    ),
    (
        "speaker-high",
        include_str!("../../../assets/hugeicons/speaker-high.svg"),
    ),
    (
        "speaker-slash",
        include_str!("../../../assets/hugeicons/speaker-slash.svg"),
    ),
    (
        "squares-four",
        include_str!("../../../assets/hugeicons/squares-four.svg"),
    ),
    (
        "text-aa",
        include_str!("../../../assets/hugeicons/text-aa.svg"),
    ),
    (
        "user-plus",
        include_str!("../../../assets/hugeicons/user-plus.svg"),
    ),
    ("users", include_str!("../../../assets/hugeicons/users.svg")),
    (
        "video-camera",
        include_str!("../../../assets/hugeicons/video-camera.svg"),
    ),
    (
        "video-camera-slash",
        include_str!("../../../assets/hugeicons/video-camera-slash.svg"),
    ),
    (
        "warning",
        include_str!("../../../assets/hugeicons/warning.svg"),
    ),
    (
        "wifi-slash",
        include_str!("../../../assets/hugeicons/wifi-slash.svg"),
    ),
    // the call's own solid icons (ZRZUR-OWN.md), one family in every call view
    (
        "call-answer",
        include_str!("../../../assets/hugeicons/call-answer.svg"),
    ),
    (
        "call-camera",
        include_str!("../../../assets/hugeicons/call-camera.svg"),
    ),
    (
        "call-camera-off",
        include_str!("../../../assets/hugeicons/call-camera-off.svg"),
    ),
    (
        "call-end",
        include_str!("../../../assets/hugeicons/call-end.svg"),
    ),
    (
        "call-headphones",
        include_str!("../../../assets/hugeicons/call-headphones.svg"),
    ),
    (
        "call-headphones-off",
        include_str!("../../../assets/hugeicons/call-headphones-off.svg"),
    ),
    (
        "call-lock",
        include_str!("../../../assets/hugeicons/call-lock.svg"),
    ),
    (
        "call-lock-open",
        include_str!("../../../assets/hugeicons/call-lock-open.svg"),
    ),
    (
        "call-mic",
        include_str!("../../../assets/hugeicons/call-mic.svg"),
    ),
    (
        "call-mic-off",
        include_str!("../../../assets/hugeicons/call-mic-off.svg"),
    ),
    (
        "call-activities",
        include_str!("../../../assets/hugeicons/call-activities.svg"),
    ),
    (
        "call-sound",
        include_str!("../../../assets/hugeicons/call-sound.svg"),
    ),
    (
        "call-react",
        include_str!("../../../assets/hugeicons/call-react.svg"),
    ),
    (
        "call-share",
        include_str!("../../../assets/hugeicons/call-share.svg"),
    ),
    (
        "arrow-square-out",
        include_str!("../../../assets/hugeicons/arrow-square-out.svg"),
    ),
    ("crown", include_str!("../../../assets/hugeicons/crown.svg")),
    (
        "eye-slash",
        include_str!("../../../assets/hugeicons/eye-slash.svg"),
    ),
    (
        "hand-waving",
        include_str!("../../../assets/hugeicons/hand-waving.svg"),
    ),
    ("hash", include_str!("../../../assets/hugeicons/hash.svg")),
    ("info", include_str!("../../../assets/hugeicons/info.svg")),
    (
        "magnifying-glass",
        include_str!("../../../assets/hugeicons/magnifying-glass.svg"),
    ),
    ("minus", include_str!("../../../assets/hugeicons/minus.svg")),
    ("plus", include_str!("../../../assets/hugeicons/plus.svg")),
    (
        "user-minus",
        include_str!("../../../assets/hugeicons/user-minus.svg"),
    ),
    (
        "users-three",
        include_str!("../../../assets/hugeicons/users-three.svg"),
    ),
    ("x", include_str!("../../../assets/hugeicons/x.svg")),
    // (lane screens) "More" under a shared screen in focus
    (
        "dots-three",
        include_str!("../../../assets/hugeicons/dots-three.svg"),
    ),
    // (fixK) the share picker's settings, its window tab and the stream settings rows
    (
        "gear-six",
        include_str!("../../../assets/hugeicons/gear-six.svg"),
    ),
    (
        "app-window",
        include_str!("../../../assets/hugeicons/app-window.svg"),
    ),
    (
        "caret-right",
        include_str!("../../../assets/hugeicons/caret-right.svg"),
    ),
    (
        "caret-left",
        include_str!("../../../assets/hugeicons/caret-left.svg"),
    ),
    (
        "sign-out",
        include_str!("../../../assets/hugeicons/sign-out.svg"),
    ),
];

thread_local! {
    static CACHE: RefCell<HashMap<String, Arc<Image>>> = RefCell::new(HashMap::new());
}

/// [`icon`] knows this name (an unknown one is an empty picture)
#[cfg(test)]
pub fn has_icon(name: &str) -> bool {
    DRAWINGS.iter().any(|(n, _)| *n == name)
}

/// `<Icon name size>` in `color` (outline, the web's default style)
pub fn icon(name: &str, size: f32, color: Hsla) -> Img {
    let c: Rgba = color.into();
    let b = |v: f32| (v.clamp(0., 1.) * 255.).round() as u8;
    let hex = format!("#{:02x}{:02x}{:02x}", b(c.r), b(c.g), b(c.b));
    let key = format!("{name}|{size}|{hex}|{}", c.a);
    let picture = CACHE.with(|cache| {
        let mut drawn = cache.borrow_mut();
        crate::ui::kit::icon::room(&mut drawn);
        drawn.entry(key)
            .or_insert_with(|| {
                let drawing = DRAWINGS.iter().find(|(n, _)| *n == name).map(|(_, s)| *s).unwrap_or("<svg></svg>");
                let start = drawing.find("<svg").and_then(|i| drawing[i..].find('>').map(|j| i + j + 1)).unwrap_or(0);
                let end = drawing.rfind("</svg>").unwrap_or(drawing.len());
                let body = drawing[start..end].replace("currentColor", &hex);
                let s = size; // GPUI draws an SVG picture at 2x its own size already
                // a plus on whole pixels, one colour (gpui `plus_path`)
                let body = if name == "plus" { crate::ui::kit::icon::plus(s, &hex) } else { body };
                let svg = format!(
                    r#"<svg xmlns="http://www.w3.org/2000/svg" width="{s}" height="{s}" viewBox="0 0 24 24" fill="none" opacity="{}"><g stroke-width="1.5">{body}</g></svg>"#,
                    c.a
                );
                Arc::new(Image::from_bytes(ImageFormat::Svg, svg.into_bytes()))
            })
            .clone()
    });
    img(picture).size(px(size)).flex_none()
}

/// (lane fixJ) [`icon`] as a vector, which a button's motion can turn and
/// scale (`kit::alive`): the same drawing and stroke.
pub fn vector_icon(name: &str, size: f32, color: Hsla) -> gpui::Svg {
    let drawing = DRAWINGS
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, s)| *s)
        .unwrap_or("<svg></svg>");
    crate::ui::kit::alive::vector(drawing, size, color, 1.5, false)
}

/// The web's colour tokens the call views use (dark theme)
pub mod tok {
    pub use super::super::frame::tok::*;
    use gpui::{Hsla, rgb};

    fn c(hex: u32) -> Hsla {
        rgb(hex).into()
    }

    /// `CALL_BG`: the chat surface sunk most of the way to the rail
    /// (`color-mix(bg-shell 30%, bg-rail)`)
    pub fn call_bg() -> Hsla {
        let t = crate::ui::frame::tok::current();
        crate::theme::tokens::mix(t.bg_shell, t.bg_rail, 0.3)
    }
    /// `--z-bg-app` / `--z-bg-rail`
    pub fn bg_app() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.bg_app
    }
    /// `--z-bg-input`
    pub fn bg_input() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.bg_input
    }
    /// `--z-box-bg`
    pub fn box_bg() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.box_solid()
    }
    /// `--z-bg-popover`
    pub fn bg_popover() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.bg_popover
    }
    /// `--z-danger-muted`: rgb(218 55 60 / 0.16)
    pub fn danger_muted() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.danger_muted
    }
    /// `--z-focus`
    pub fn focus() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.focus
    }
    /// `--z-on-accent`
    pub fn on_accent() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.on_accent
    }
    /// `--z-btn-primary-hover` (`--z-accent-hover`)
    pub fn accent_hover() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.accent_hover
    }
    /// `--z-link`
    pub fn link() -> Hsla {
        let t = crate::ui::frame::tok::current();
        t.link
    }
}

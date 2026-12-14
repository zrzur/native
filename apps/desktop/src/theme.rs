//! Zrzur's "Midnight Pulse" palette, from the web app's
//! `components/ui/themes/zrzurTheme.ts` (release 26.5.2). Same names, same
//! values, so the two apps look the same.

use gpui::{Hsla, Rgba, rgb};

fn c(hex: u32) -> Hsla {
    Hsla::from(Rgba::from(rgb(hex)))
}

#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub bg_app: Hsla,
    pub bg_rail: Hsla,
    pub bg_sidebar: Hsla,
    pub bg_chat: Hsla,
    pub boxed: Hsla,
    pub box_top: Hsla,
    pub bg_input: Hsla,
    pub card: Hsla,
    pub card_hover: Hsla,
    pub field: Hsla,
    pub float_border: Hsla,
    pub float_divider: Hsla,
    pub float_hover: Hsla,
    pub hover: Hsla,
    pub selected: Hsla,
    pub header_primary: Hsla,
    pub fg_primary: Hsla,
    pub fg_secondary: Hsla,
    pub fg_muted: Hsla,
    pub channels_default: Hsla,
    pub accent: Hsla,
    pub accent_hover: Hsla,
    pub accent_pressed: Hsla,
    pub accent_text: Hsla,
    pub accent_focus: Hsla,
    pub link: Hsla,
    pub highlight: Hsla,
    pub mention_text: Hsla,
    pub mention_badge: Hsla,
    pub border_soft: Hsla,
    pub slate1: Hsla,
    pub slate2: Hsla,
    pub live: Hsla,
    pub error: Hsla,
    pub danger: Hsla,
    pub success: Hsla,
    pub warning: Hsla,
    pub idle: Hsla,
    pub dnd: Hsla,
    pub offline: Hsla,
}

impl Palette {
    pub fn dark() -> Self {
        Self {
            bg_app: c(0x0A0B12),
            bg_rail: c(0x0A0B12),
            bg_sidebar: c(0x11121C),
            bg_chat: c(0x11121C),
            boxed: c(0x191B2A),
            box_top: c(0x1C1E2E),
            bg_input: c(0x0D0E17),
            card: c(0x141522),
            card_hover: c(0x181A28),
            field: c(0x1D1F31),
            float_border: c(0x212335),
            float_divider: c(0x242739),
            float_hover: c(0x1F2234),
            hover: c(0x181A27),
            selected: c(0x1D1F31),
            header_primary: c(0xF7F8FC),
            fg_primary: c(0xF0F1F8),
            fg_secondary: c(0xA1A5B8),
            fg_muted: c(0x979BB1),
            channels_default: c(0x9095AE),
            accent: c(0xE0195F),
            accent_hover: c(0xC8155A),
            accent_pressed: c(0xB0124F),
            accent_text: c(0xFF7AA8),
            accent_focus: c(0xF03C78),
            link: c(0x64A9FF),
            highlight: c(0xFF7AA8),
            mention_text: c(0xFFC4DA),
            mention_badge: c(0xE0195F),
            border_soft: c(0x22253A),
            slate1: c(0x20233A),
            slate2: c(0x2E3249),
            live: c(0x55DCC8),
            error: c(0xF27488),
            danger: c(0xD92D2D),
            success: c(0x55DCC8),
            warning: c(0xF3B96B),
            idle: c(0xF3B96B),
            dnd: c(0xF27488),
            offline: c(0x7E8299),
        }
    }

    /// Presence dot colour, by the server's presence name.
    pub fn presence(&self, presence: Option<&str>, online: bool) -> Hsla {
        if !online {
            return self.offline;
        }
        match presence {
            Some("Idle") => self.idle,
            Some("Busy") => self.dnd,
            Some("Focus") => self.link,
            Some("Invisible") => self.offline,
            _ => self.live,
        }
    }
}

/// Interface font. Windows: Segoe UI covers Latin and Arabic; the web's
/// Inter + IBM Plex Sans Arabic get bundled once their font files are added
/// to `assets/fonts` (OFL).
pub const UI_FONT: &str = if cfg!(target_os = "windows") {
    "Segoe UI"
} else if cfg!(target_os = "macos") {
    ".SystemUIFont"
} else {
    "Noto Sans"
};

pub const MONO_FONT: &str = if cfg!(target_os = "windows") { "Cascadia Mono" } else { "Menlo" };

/// Layout sizes from the web app (ServerList, ServerSidebar, MemberSidebar).
pub mod sizes {
    pub const RAIL: f32 = 72.0;
    pub const RAIL_ICON: f32 = 48.0;
    pub const SIDEBAR: f32 = 240.0;
    pub const MEMBERS: f32 = 240.0;
    pub const HEADER: f32 = 48.0;
    pub const AVATAR: f32 = 40.0;
}

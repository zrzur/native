//! The theme library and the Appearance presets, one to one from the web:
//! `components/ui/themes/themeLibrary.ts` (`THEME_LIBRARY`, generated from
//! it: same ids, names, values) and `appearancePresets.ts`
//! (`APPEARANCE_PRESETS`, `LISTED_THEME_PRESETS`).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Collection {
    Luxury,
    Midnight,
    Warm,
    Light,
}

/// `THEME_COLLECTIONS`: collections in the order they appear.
pub const COLLECTIONS: [Collection; 4] = [Collection::Luxury, Collection::Midnight, Collection::Warm, Collection::Light];

/// `ThemeAccessibility`: reading aids that come with a theme.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Accessibility {
    pub font_scale: Option<f32>,
    pub focus_ring: bool,
    pub underline_links: bool,
    pub reduce_motion: bool,
}

/// `LibraryTheme`: a full palette (colours as 0xRRGGBB).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LibraryTheme {
    pub id: &'static str,
    pub name: &'static str,
    pub collection: Collection,
    pub dark: bool,
    pub featured: bool,
    /// English source text (a msgid where the web translates it)
    pub description: &'static str,
    pub rail: u32,
    pub nav: u32,
    pub chat: u32,
    pub raised: u32,
    pub input: u32,
    pub floating: u32,
    pub hover: u32,
    pub selected: u32,
    pub border_soft: u32,
    pub fg: u32,
    pub fg2: u32,
    pub muted: u32,
    pub accent: u32,
    pub fill: u32,
    pub fill_hover: u32,
    pub fill_pressed: u32,
    pub accent_text: u32,
    pub link: u32,
    pub highlight: u32,
    pub online: u32,
    pub idle: u32,
    pub error: u32,
    pub danger: u32,
    pub offline: u32,
    /// text on the fill (white without it)
    pub on_fill: Option<u32>,
    /// the chat wash (`gradient`), its two stops
    pub gradient: (u32, u32),
    pub accessibility: Option<Accessibility>,
}

pub fn library_theme(id: &str) -> Option<&'static LibraryTheme> {
    THEME_LIBRARY.iter().find(|t| t.id == id)
}

/// `activeLibraryTheme`: the chosen preset is a library theme made for the
/// current mode.
pub fn active_library_theme(preset: &str, dark: bool) -> Option<&'static LibraryTheme> {
    library_theme(preset).filter(|t| t.dark == dark)
}

/// `AppearancePreset`
#[derive(Clone, Debug, PartialEq)]
pub struct AppearancePreset {
    pub id: &'static str,
    /// English name (msgid)
    pub name: &'static str,
    pub description: &'static str,
    pub accent: u32,
    /// muted chrome for outline icons, never the action accent
    pub icon_accent: u32,
    /// preview swatches: app / sidebar / chat / raised
    pub swatches: [u32; 4],
    pub dark: bool,
    /// the small dots on the tile: highlight and link colours
    pub dots: [u32; 2],
    pub radius: Option<f32>,
    pub density: Option<super::tokens::Density>,
}

/// `APPEARANCE_PRESETS` (the four packs), then `LISTED_THEME_PRESETS`.
pub fn appearance_presets() -> Vec<AppearancePreset> {
    use super::tokens::{Density, dark as d, light as l};
    let mut out = vec![
        AppearancePreset {
            id: "signature-dark",
            name: "Midnight Pulse",
            description: "Gaming dark: deep midnight panels, Raspberry for actions and Neon Pink for highlights.",
            accent: d::ACCENT_DEFAULT,
            icon_accent: d::ICON_DEFAULT,
            swatches: [d::BG_APP, d::BG_SIDEBAR, d::BG_CHAT, d::BG_RAISED],
            dark: true,
            dots: [d::HIGHLIGHT, d::LINK],
            radius: None,
            density: Some(Density::Comfortable),
        },
        AppearancePreset {
            id: "graphite",
            name: "Graphite",
            description: "Cool graphite panels for long sessions. Same raspberry actions and pink highlights.",
            accent: d::ACCENT_DEFAULT,
            icon_accent: 0xA8ADB8,
            swatches: [0x101114, 0x17191E, 0x1E2128, 0x282C34],
            dark: true,
            dots: [d::HIGHLIGHT, d::LINK],
            radius: None,
            density: None,
        },
        AppearancePreset {
            id: "amoled",
            name: "AMOLED",
            description: "Near-black for OLED screens. Soft steps so the eye stays comfortable.",
            accent: d::ACCENT_DEFAULT,
            icon_accent: d::ICON_DEFAULT,
            swatches: [0x000000, 0x070708, 0x0E0E10, 0x18181C],
            dark: true,
            dots: [d::HIGHLIGHT, d::LINK],
            radius: None,
            density: None,
        },
        AppearancePreset {
            id: "daylight",
            name: "Daylight",
            description: "Clean light surfaces with deep ink text and Raspberry actions.",
            accent: d::ACCENT_DEFAULT,
            icon_accent: l::FG_MUTED,
            swatches: [l::BG_APP, l::BG_SIDEBAR, l::BG_CHAT, l::BG_RAISED],
            dark: false,
            dots: [l::MENTION_TEXT, l::LINK],
            radius: None,
            density: None,
        },
    ];
    for id in LISTED_LIBRARY_THEMES {
        if let Some(t) = library_theme(id) {
            out.push(AppearancePreset {
                id: t.id,
                name: t.name,
                description: t.description,
                accent: t.accent,
                icon_accent: t.muted,
                swatches: [t.rail, t.nav, t.chat, t.raised],
                dark: t.dark,
                dots: [t.highlight, t.link],
                radius: None,
                density: None,
            });
        }
    }
    out
}

pub fn appearance_preset(id: &str) -> Option<AppearancePreset> {
    appearance_presets().into_iter().find(|p| p.id == id)
}

/// Library themes with a place on the Appearance page, after the four packs.
pub const LISTED_LIBRARY_THEMES: [&str; 11] = [
    "high-contrast",
    "paper",
    "desert-dawn",
    "obsidian-rose",
    "midnight-purple",
    "nebula",
    "royal-navy",
    "deep-ocean",
    "emerald-night",
    "crimson-eclipse",
    "amber-noir",
];

#[rustfmt::skip]
pub const THEME_LIBRARY: &[LibraryTheme] = &[
    LibraryTheme { id: "zrzur-blue", name: "Zrzur Blue", collection: Collection::Midnight, dark: true, featured: true, description: "The colours of the bird: navy panels, Zrzur Blue for actions and warm amber for mentions.", rail: 0x0F1220, nav: 0x151A2B, chat: 0x191E31, raised: 0x222944, input: 0x1F2640, floating: 0x0C0F1A, hover: 0x1F2640, selected: 0x23366B, border_soft: 0x2C3555, fg: 0xF3F5FC, fg2: 0xB9C1D9, muted: 0x9AA3BD, accent: 0x4D8DFF, fill: 0x1062EB, fill_hover: 0x0D55CF, fill_pressed: 0x0B4AB5, accent_text: 0x74A6FF, link: 0x82BBFF, highlight: 0xF6AB2D, online: 0x3DD9B4, idle: 0xF3B96B, error: 0xF27488, danger: 0xCC4159, offline: 0x7D86A0, on_fill: None, gradient: (0x191E31, 0x191E31), accessibility: None },
    LibraryTheme { id: "zrzur-blue-light", name: "Zrzur Blue Light", collection: Collection::Light, dark: false, featured: true, description: "Bright and friendly: white panels, Zrzur Blue for actions and amber for mentions.", rail: 0xE8EDF7, nav: 0xF1F4FA, chat: 0xFFFFFF, raised: 0xF3F6FB, input: 0xEEF2F9, floating: 0xFFFFFF, hover: 0xE6ECF7, selected: 0xD9E4F7, border_soft: 0xDCE2EE, fg: 0x191C2A, fg2: 0x4A5168, muted: 0x646B80, accent: 0x1062EB, fill: 0x1062EB, fill_hover: 0x0D55CF, fill_pressed: 0x0B4AB5, accent_text: 0x0F5BD9, link: 0x0B4FB8, highlight: 0x9A5C00, online: 0x1C8577, idle: 0x926400, error: 0xB4233B, danger: 0xC0334F, offline: 0x7E8896, on_fill: None, gradient: (0xFFFFFF, 0xFFFFFF), accessibility: None },
    LibraryTheme { id: "obsidian-rose", name: "Obsidian Rose", collection: Collection::Luxury, dark: true, featured: false, description: "Near-black stone with soft rose actions and warm gold highlights.", rail: 0x0B0A0D, nav: 0x141117, chat: 0x19151C, raised: 0x231D26, input: 0x231D26, floating: 0x09080A, hover: 0x201A23, selected: 0x322C34, border_soft: 0x342E36, fg: 0xF3EEF2, fg2: 0xB5A8B2, muted: 0x998E97, accent: 0xE0628F, fill: 0xB85075, fill_hover: 0xA24667, fill_pressed: 0x903E5B, accent_text: 0xE0628F, link: 0x8AB4FF, highlight: 0xF2A65A, online: 0x55DCC8, idle: 0xF3B96B, error: 0xF27488, danger: 0xCC4159, offline: 0x867C85, on_fill: None, gradient: (0x19151C, 0x231922), accessibility: None },
    LibraryTheme { id: "carbon-black", name: "Carbon Black", collection: Collection::Luxury, dark: true, featured: false, description: "", rail: 0x0A0A0B, nav: 0x121314, chat: 0x17181A, raised: 0x212327, input: 0x212327, floating: 0x080809, hover: 0x1E1F22, selected: 0x2F3135, border_soft: 0x313337, fg: 0xECEEF1, fg2: 0xA7ADB6, muted: 0x8D929A, accent: 0x9AA5B5, fill: 0x6C747F, fill_hover: 0x5F6670, fill_pressed: 0x545A63, accent_text: 0x9AA5B5, link: 0x7FB0FF, highlight: 0xE3B65C, online: 0x55DCC8, idle: 0xF3B96B, error: 0xF27488, danger: 0xCC4159, offline: 0x7C8087, on_fill: None, gradient: (0x17181A, 0x1E1F22), accessibility: None },
    LibraryTheme { id: "graphite-steel", name: "Graphite Steel", collection: Collection::Luxury, dark: true, featured: false, description: "", rail: 0x0E1013, nav: 0x161A1F, chat: 0x1B2026, raised: 0x252B33, input: 0x252B33, floating: 0x0B0D0F, hover: 0x22272E, selected: 0x333941, border_soft: 0x353B43, fg: 0xEAF0F6, fg2: 0xA3AEBB, muted: 0x8B94A0, accent: 0x6E9BD1, fill: 0x54769F, fill_hover: 0x4A688C, fill_pressed: 0x425C7C, accent_text: 0x6E9BD1, link: 0x7DB6FF, highlight: 0xE8A25F, online: 0x55DCC8, idle: 0xF3B96B, error: 0xF27488, danger: 0xCC4159, offline: 0x7A838E, on_fill: None, gradient: (0x1B2026, 0x1F262F), accessibility: None },
    LibraryTheme { id: "amoled-pure", name: "AMOLED Pure", collection: Collection::Luxury, dark: true, featured: false, description: "", rail: 0x000000, nav: 0x000000, chat: 0x000000, raised: 0x121214, input: 0x121214, floating: 0x000000, hover: 0x0C0C0D, selected: 0x222224, border_soft: 0x242426, fg: 0xF2F2F5, fg2: 0xA6A6B0, muted: 0x888890, accent: 0x9D7BFF, fill: 0x7E62CC, fill_hover: 0x6F56B4, fill_pressed: 0x624C9F, accent_text: 0x9D7BFF, link: 0x64A9FF, highlight: 0xFF5BA8, online: 0x55DCC8, idle: 0xF3B96B, error: 0xF27488, danger: 0xCC4159, offline: 0x74747B, on_fill: None, gradient: (0x000000, 0x08060D), accessibility: None },
    LibraryTheme { id: "midnight-purple", name: "Midnight Purple", collection: Collection::Midnight, dark: true, featured: false, description: "Deep violet panels with lavender actions and pink highlights.", rail: 0x0E0A18, nav: 0x161126, chat: 0x1B152E, raised: 0x261E3E, input: 0x261E3E, floating: 0x0B0813, hover: 0x221B38, selected: 0x342D4B, border_soft: 0x362F4D, fg: 0xF2EEFB, fg2: 0xABA3C2, muted: 0x9189A7, accent: 0xB497FF, fill: 0x7A67AD, fill_hover: 0x6B5B98, fill_pressed: 0x5F5087, accent_text: 0xB497FF, link: 0x7DB2FF, highlight: 0xFF7FC1, online: 0x55DCC8, idle: 0xF3B96B, error: 0xF27488, danger: 0xCC4159, offline: 0x807896, on_fill: None, gradient: (0x1B152E, 0x231C38), accessibility: None },
    LibraryTheme { id: "royal-navy", name: "Royal Navy", collection: Collection::Midnight, dark: true, featured: false, description: "Dark navy panels with bright blue actions and gold highlights.", rail: 0x070C1A, nav: 0x0D1428, chat: 0x111A33, raised: 0x1A2546, input: 0x1A2546, floating: 0x060A15, hover: 0x17213F, selected: 0x293353, border_soft: 0x2B3554, fg: 0xEEF2FA, fg2: 0xA0AAC3, muted: 0x8690A9, accent: 0x4D8DFF, fill: 0x3E71CC, fill_hover: 0x3763B4, fill_pressed: 0x30589F, accent_text: 0x4D8DFF, link: 0x7CB6FF, highlight: 0xF2C14E, online: 0x55DCC8, idle: 0xF3B96B, error: 0xF27488, danger: 0xCC4159, offline: 0x757F98, on_fill: None, gradient: (0x111A33, 0x14203D), accessibility: None },
    LibraryTheme { id: "deep-ocean", name: "Deep Ocean", collection: Collection::Midnight, dark: true, featured: false, description: "Dark sea teal with turquoise actions and coral highlights.", rail: 0x051216, nav: 0x0A1C22, chat: 0x0D232B, raised: 0x15313B, input: 0x15313B, floating: 0x040E12, hover: 0x122C35, selected: 0x243F48, border_soft: 0x26414A, fg: 0xECF6F7, fg2: 0x9DB6BC, muted: 0x839CA2, accent: 0x2EC4C4, fill: 0x1E8181, fill_hover: 0x1A7272, fill_pressed: 0x176565, accent_text: 0x2EC4C4, link: 0x6FC0FF, highlight: 0xFF9F7A, online: 0x55DCC8, idle: 0xF3B96B, error: 0xF27488, danger: 0xCC4159, offline: 0x728A91, on_fill: None, gradient: (0x0D232B, 0x0F2B33), accessibility: None },
    LibraryTheme { id: "nebula", name: "Nebula", collection: Collection::Midnight, dark: true, featured: false, description: "Deep space indigo with orchid actions and icy blue highlights.", rail: 0x0C0B1D, nav: 0x15132E, chat: 0x1A1838, raised: 0x252249, input: 0x252249, floating: 0x0A0917, hover: 0x211F43, selected: 0x333055, border_soft: 0x353257, fg: 0xF1EFFB, fg2: 0xAAA6C6, muted: 0x908CAC, accent: 0xD17BFF, fill: 0x9659B8, fill_hover: 0x844EA2, fill_pressed: 0x754590, accent_text: 0xD17BFF, link: 0x7DB2FF, highlight: 0x7FD8FF, online: 0x55DCC8, idle: 0xF3B96B, error: 0xF27488, danger: 0xCC4159, offline: 0x7F7B9B, on_fill: None, gradient: (0x1A1838, 0x231D42), accessibility: None },
    LibraryTheme { id: "emerald-night", name: "Emerald Night", collection: Collection::Warm, dark: true, featured: false, description: "Night green panels with emerald actions and gold highlights.", rail: 0x070F0C, nav: 0x0D1A15, chat: 0x11201A, raised: 0x192D25, input: 0x192D25, floating: 0x060C0A, hover: 0x162821, selected: 0x283B33, border_soft: 0x2A3D35, fg: 0xECF5F0, fg2: 0xA0B5AA, muted: 0x869A90, accent: 0x34C98B, fill: 0x218159, fill_hover: 0x1D724E, fill_pressed: 0x1A6545, accent_text: 0x34C98B, link: 0x78B8FF, highlight: 0xF2C14E, online: 0x55DCC8, idle: 0xF3B96B, error: 0xF27488, danger: 0xCC4159, offline: 0x75887F, on_fill: None, gradient: (0x11201A, 0x132820), accessibility: None },
    LibraryTheme { id: "forest-shadow", name: "Forest Shadow", collection: Collection::Warm, dark: true, featured: false, description: "", rail: 0x0D0F0B, nav: 0x161A13, chat: 0x1B2018, raised: 0x262C21, input: 0x262C21, floating: 0x0A0C09, hover: 0x22281E, selected: 0x343A2F, border_soft: 0x363C31, fg: 0xEFF1EA, fg2: 0xAAB09E, muted: 0x909686, accent: 0xA9BE5E, fill: 0x6C7A3C, fill_hover: 0x5F6B35, fill_pressed: 0x545F2F, accent_text: 0xA9BE5E, link: 0x82B7F5, highlight: 0xE8A25F, online: 0x55DCC8, idle: 0xF3B96B, error: 0xF27488, danger: 0xCC4159, offline: 0x7F8576, on_fill: None, gradient: (0x1B2018, 0x22281C), accessibility: None },
    LibraryTheme { id: "crimson-eclipse", name: "Crimson Eclipse", collection: Collection::Warm, dark: true, featured: false, description: "Dark wine panels with crimson actions and amber highlights.", rail: 0x12070A, nav: 0x1C0D12, chat: 0x221117, raised: 0x2F1921, input: 0x2F1921, floating: 0x0E0608, hover: 0x2A161E, selected: 0x3D282F, border_soft: 0x3F2A31, fg: 0xF7EDEF, fg2: 0xB9A2A8, muted: 0x9E888E, accent: 0xF0526E, fill: 0xCA455C, fill_hover: 0xB23D51, fill_pressed: 0x9E3648, accent_text: 0xF0526E, link: 0x8DB4FF, highlight: 0xFFB86B, online: 0x55DCC8, idle: 0xF3B96B, error: 0xF27488, danger: 0xCC4159, offline: 0x8C777D, on_fill: None, gradient: (0x221117, 0x2C141B), accessibility: None },
    LibraryTheme { id: "amber-noir", name: "Amber Noir", collection: Collection::Warm, dark: true, featured: false, description: "Warm black with amber actions and coral highlights.", rail: 0x0F0C08, nav: 0x18140E, chat: 0x1D1811, raised: 0x29221A, input: 0x29221A, floating: 0x0C0A06, hover: 0x251F17, selected: 0x373029, border_soft: 0x39332B, fg: 0xF6F1EA, fg2: 0xB5AB9C, muted: 0x9A9183, accent: 0xF2A93B, fill: 0x966925, fill_hover: 0x845C21, fill_pressed: 0x75521D, accent_text: 0xF2A93B, link: 0x86B6FF, highlight: 0xFF7A6B, online: 0x55DCC8, idle: 0xF3B96B, error: 0xF27488, danger: 0xCC4159, offline: 0x877F72, on_fill: None, gradient: (0x1D1811, 0x281F13), accessibility: None },
    LibraryTheme { id: "arctic-light", name: "Arctic Light", collection: Collection::Light, dark: false, featured: false, description: "", rail: 0xE3ECF5, nav: 0xF2F6FB, chat: 0xFFFFFF, raised: 0xFFFFFF, input: 0xEBF1F8, floating: 0xFFFFFF, hover: 0xE7EBF1, selected: 0xDBE7F8, border_soft: 0xD1D9E1, fg: 0x0F1B2D, fg2: 0x475569, muted: 0x646F7F, accent: 0x2F7DE1, fill: 0x2B73CF, fill_hover: 0x2665B6, fill_pressed: 0x225AA1, accent_text: 0x296EC6, link: 0x1D63C2, highlight: 0xB84371, online: 0x1C8577, idle: 0x926400, error: 0xB4233B, danger: 0xC0334F, offline: 0x7E8896, on_fill: None, gradient: (0xFFFFFF, 0xF8FAFE), accessibility: None },
    LibraryTheme { id: "pearl-rose", name: "Pearl Rose", collection: Collection::Light, dark: false, featured: false, description: "", rail: 0xF1E5EA, nav: 0xF9F2F5, chat: 0xFFFDFD, raised: 0xFFFFFF, input: 0xF5ECF0, floating: 0xFFFFFF, hover: 0xEDE7EB, selected: 0xF4DFE7, border_soft: 0xDED3D7, fg: 0x2A1720, fg2: 0x5C4651, muted: 0x796770, accent: 0xD2557F, fill: 0xBD4D72, fill_hover: 0xA64464, fill_pressed: 0x933C59, accent_text: 0xB5496D, link: 0x3A64B8, highlight: 0x7557CD, online: 0x1C8577, idle: 0x926400, error: 0xB4233B, danger: 0xC0334F, offline: 0x8D7D85, on_fill: None, gradient: (0xFFFDFD, 0xFDF7F9), accessibility: None },
    LibraryTheme { id: "cloud-slate", name: "Cloud Slate", collection: Collection::Light, dark: false, featured: false, description: "", rail: 0xE1E5EA, nav: 0xEFF2F5, chat: 0xFAFBFC, raised: 0xFFFFFF, input: 0xE8ECF0, floating: 0xFFFFFF, hover: 0xE4E7EB, selected: 0xDCE2E8, border_soft: 0xCFD3D7, fg: 0x1A2129, fg2: 0x4A5562, muted: 0x646C76, accent: 0x4F6D8A, fill: 0x4F6D8A, fill_hover: 0x466079, fill_pressed: 0x3E556C, accent_text: 0x4F6D8A, link: 0x2F66A8, highlight: 0xAB4D6B, online: 0x1C8577, idle: 0x926400, error: 0xB4233B, danger: 0xC0334F, offline: 0x7F8790, on_fill: None, gradient: (0xFAFBFC, 0xF4F6F8), accessibility: None },
    LibraryTheme { id: "high-contrast", name: "High Contrast", collection: Collection::Midnight, dark: true, featured: false, description: "Pure black and white with a bright accent, larger text, clear focus rings and underlined links, for low vision and bright screens.", rail: 0x000000, nav: 0x0B0B0B, chat: 0x000000, raised: 0x1A1A1A, input: 0x242424, floating: 0x1A1A1A, hover: 0x1F1F1F, selected: 0x003A57, border_soft: 0x8A8A8A, fg: 0xFFFFFF, fg2: 0xF0F0F0, muted: 0xBDBDBD, accent: 0x4CC2FF, fill: 0x4CC2FF, fill_hover: 0x68CBFF, fill_pressed: 0x41A5D9, accent_text: 0x4CC2FF, link: 0x7FD4FF, highlight: 0xFFD24C, online: 0x3DD9B4, idle: 0xF3B96B, error: 0xFF8A8A, danger: 0xC8102E, offline: 0xA0A0A0, on_fill: Some(0x000000), gradient: (0x000000, 0x000000), accessibility: Some(Accessibility { font_scale: Some(1.1), focus_ring: true, underline_links: true, reduce_motion: true }) },
    LibraryTheme { id: "paper", name: "Paper", collection: Collection::Light, dark: false, featured: false, description: "A calm light theme in soft paper tones for bright rooms and daytime reading.", rail: 0xEDE6DA, nav: 0xF3EDE3, chat: 0xFBF8F2, raised: 0xF7F3EC, input: 0xE9E1D4, floating: 0xF7F3EC, hover: 0xE8E0D2, selected: 0xE6E0FB, border_soft: 0xD8CDBB, fg: 0x2B2620, fg2: 0x5C5348, muted: 0x6B6154, accent: 0x6A52C7, fill: 0x6A52C7, fill_hover: 0x5C45B5, fill_pressed: 0x4F3A9E, accent_text: 0x6A52C7, link: 0x2B5A9E, highlight: 0x94491F, online: 0x1C8577, idle: 0x926400, error: 0xB4233B, danger: 0xC0334F, offline: 0x7F8790, on_fill: None, gradient: (0xFBF8F2, 0xFBF8F2), accessibility: None },
    LibraryTheme { id: "desert-dawn", name: "Desert Dawn", collection: Collection::Warm, dark: true, featured: false, description: "A warm dark theme in sand and copper tones, easy on the eyes in the evening.", rail: 0x15110D, nav: 0x211A14, chat: 0x1C1712, raised: 0x2A2119, input: 0x31271D, floating: 0x2A2119, hover: 0x2A2119, selected: 0x5A3A1C, border_soft: 0x3D3126, fg: 0xF3E9DC, fg2: 0xCBB9A4, muted: 0xA99781, accent: 0xE0995A, fill: 0xE0995A, fill_hover: 0xE4A773, fill_pressed: 0xBE824D, accent_text: 0xE0995A, link: 0x8FC1E8, highlight: 0xF2C265, online: 0x3DD9B4, idle: 0xF3B96B, error: 0xF2837B, danger: 0xB8453A, offline: 0x8A7B6B, on_fill: Some(0x1C1208), gradient: (0x1C1712, 0x1C1712), accessibility: None },
];

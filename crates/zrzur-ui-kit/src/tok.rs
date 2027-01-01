//! The frame's colours, by their web token names. (lane kit, review item 5)
//! They follow the theme in effect: `kit::set_theme` hands its
//! tokens to [`set`], so the 1800 `tok::*()` call sites switch with
//! light mode, presets and accents without a `cx`. Until a theme is set
//! they are Midnight Pulse (`Tokens::default()`), the values these
//! functions returned before.

use gpui::Hsla;

use crate::theme::Tokens;
use std::{cell::RefCell, sync::Arc};

thread_local! {
    static CURRENT: RefCell<Option<Arc<Tokens>>> = const { RefCell::new(None) };
}

/// Use these tokens from now on (called by `kit::set_theme`).
pub fn set(tokens: Arc<Tokens>) {
    CURRENT.with(|t| *t.borrow_mut() = Some(tokens));
}

/// The tokens in effect on this thread (the UI thread sets them).
pub fn current() -> Arc<Tokens> {
    CURRENT.with(|t| {
        t.borrow_mut()
            .get_or_insert_with(|| Arc::new(Tokens::default()))
            .clone()
    })
}

fn read<R>(f: impl FnOnce(&Tokens) -> R) -> R {
    CURRENT.with(|t| {
        let mut t = t.borrow_mut();
        f(t.get_or_insert_with(|| Arc::new(Tokens::default())))
    })
}

/// `--z-bg-frame`: the title bar and the server rail
pub fn bg_frame() -> Hsla {
    read(|t| t.bg_frame)
}
/// `--z-bg-sidebar` / `--z-bg-nav`
pub fn bg_sidebar() -> Hsla {
    read(|t| t.bg_sidebar)
}
/// `--z-bg-raised`
pub fn bg_raised() -> Hsla {
    read(|t| t.bg_raised)
}
/// `--z-bg-dock` (brand shell)
pub fn bg_dock() -> Hsla {
    read(|t| t.bg_dock)
}
/// `--z-nav-hover`
pub fn nav_hover() -> Hsla {
    read(|t| t.nav_hover)
}
/// `--z-nav-selected`
pub fn nav_selected() -> Hsla {
    read(|t| t.nav_selected)
}
/// `--z-border-subtle`: rgb(255 255 255 / 0.06)
pub fn border_subtle() -> Hsla {
    read(|t| t.border_subtle)
}
/// `--z-border-soft`
pub fn border_soft() -> Hsla {
    read(|t| t.border_soft)
}
/// `--z-border-strong` (slate 2)
pub fn border_strong() -> Hsla {
    read(|t| t.border_strong)
}
/// `--z-dock-border`: fg-primary 9%
pub fn dock_border() -> Hsla {
    read(|t| t.fg_primary.opacity(0.09))
}
pub fn fg_primary() -> Hsla {
    read(|t| t.fg_primary)
}
pub fn fg_secondary() -> Hsla {
    read(|t| t.fg_secondary)
}
pub fn fg_muted() -> Hsla {
    read(|t| t.fg_muted)
}
/// `--z-icon-muted` (= `--z-nav-icon`), as the browser resolves it
pub fn icon_muted() -> Hsla {
    read(|t| t.icon_muted)
}
/// `--z-icon-neutral`
pub fn icon_neutral() -> Hsla {
    read(|t| t.icon_neutral)
}
/// `--z-icon-accent` (lane icons): what icon.css mixes 18% of into
/// `currentColor` for icons without a role colour
pub fn icon_accent() -> Hsla {
    read(|t| t.icon_accent)
}
/// `--z-icon-hover`
pub fn icon_hover() -> Hsla {
    read(|t| t.icon_hover)
}
/// `--z-icon-active` (accent text)
pub fn icon_active() -> Hsla {
    read(|t| t.icon_active)
}
pub fn accent() -> Hsla {
    read(|t| t.accent)
}
/// `--z-accent-fill`: the filled buttons' colour
pub fn accent_fill() -> Hsla {
    read(|t| t.accent_fill)
}
pub fn mention_badge() -> Hsla {
    read(|t| t.mention_badge)
}
/// `--z-unread` (header primary)
pub fn unread() -> Hsla {
    read(|t| t.unread)
}
/// `--z-danger` (text and icons)
pub fn danger() -> Hsla {
    read(|t| t.danger)
}
/// `--z-danger-strong` (fills)
pub fn danger_strong() -> Hsla {
    read(|t| t.danger_strong)
}
pub fn presence_online() -> Hsla {
    read(|t| t.presence_online)
}
pub fn status_warning() -> Hsla {
    read(|t| t.status_warning)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Hsla, hex: u32, alpha: f32) {
        let a: gpui::Rgba = a.into();
        let b: gpui::Rgba = gpui::rgb(hex);
        let d = (a.r - b.r).abs() + (a.g - b.g).abs() + (a.b - b.b).abs();
        assert!(
            d < 0.03 && (a.a - alpha).abs() < 0.01,
            "{a:?} vs #{hex:06X}/{alpha}"
        );
    }

    /// Midnight Pulse: the values the frame used before it followed the theme.
    #[test]
    fn default_is_midnight_pulse() {
        close(bg_frame(), 0x0A0B12, 1.);
        close(bg_sidebar(), 0x11121C, 1.);
        close(bg_raised(), 0x191B2A, 1.);
        close(border_soft(), 0x22253A, 1.);
        close(border_strong(), 0x2E3249, 1.);
        close(fg_primary(), 0xF0F1F8, 1.);
        close(fg_secondary(), 0xA1A5B8, 1.);
        close(accent(), 0xE0195F, 1.);
        close(danger(), 0xF27488, 1.);
        close(danger_strong(), 0xD93A40, 1.); // brand fill (web --z-danger-strong)
    }

    /// Light mode reaches every `tok::*()` caller.
    #[test]
    fn follows_light_theme() {
        let s = crate::theme::ThemeSettings {
            dark: false,
            ..Default::default()
        };
        set(Arc::new(Tokens::compute(&s)));
        assert!(fg_primary().l < 0.4, "light theme ink is dark");
        assert!(bg_sidebar().l > 0.6, "light theme sidebar is light");
        set(Arc::new(Tokens::default()));
    }
}

//! (lane infra) The one place for corner radii, spacing and motion
//! durations used as fixed values (stack research 2026-12-15 item 7,
//! Maher: K38). Re-exported as `theme::tokens::{radius, space, motion}`.
//!
//! - The web's own named tokens stay on [`super::tokens::Tokens`]
//!   (`RADIUS_XS/SM/MD/LG/PILL` = `--z-radius-*`, `shape_*()` which follow
//!   the Appearance corner setting, `MOTION_FAST_MS/BASE_MS`). Prefer those
//!   when the web names the value.
//! - These scales name the raw px values screens repeat today
//!   (`rounded(px(8.))` 205×, `px(10.)` 174×, `px(6.)` 112× …) so new code
//!   writes `radius::MD` instead of `px(8.)`. Old literals move over in the
//!   crate-split pause, not file by file now.
//!
//! All values are logical px (`gpui::px(radius::MD)`) or `Duration`s.

// the scales are for new code; old literals move over in the split pause
#![allow(dead_code)]

/// Corner radii (px), smallest to round: xs 4, sm 6, md 8, lg 10, xl 12,
/// xxl 14, card 16, pill.
pub mod radius {
    /// 4: small marks, badges, inline code
    pub const XS: f32 = 4.;
    /// 6: chips, small rows, tooltips
    pub const SM: f32 = 6.;
    /// 8: list rows, buttons in dense places (the most used)
    pub const MD: f32 = 8.;
    /// 10: fields, buttons (`--z-radius` default)
    pub const LG: f32 = 10.;
    /// 12: dock, raised panels
    pub const XL: f32 = 12.;
    /// 14: popover cards
    pub const XXL: f32 = 14.;
    /// 16: cards and dialogs at the default corner setting (`--z-radius-lg`)
    pub const CARD: f32 = 16.;
    /// fully round ends (`--z-radius-pill`)
    pub const PILL: f32 = 9999.;
}

/// Spacing for gaps, padding and margins (px), on the 2/4 px grid the web
/// uses: xxs 2, xs 4, sm 6, md 8, lg 12, xl 16, xxl 24, xxxl 32, plus the
/// in-between steps screens repeat (10, 14, 20).
pub mod space {
    pub const XXS: f32 = 2.;
    pub const XS: f32 = 4.;
    pub const SM: f32 = 6.;
    /// the most used gap
    pub const MD: f32 = 8.;
    pub const MD_PLUS: f32 = 10.;
    pub const LG: f32 = 12.;
    pub const LG_PLUS: f32 = 14.;
    pub const XL: f32 = 16.;
    pub const XL_PLUS: f32 = 20.;
    pub const XXL: f32 = 24.;
    pub const XXXL: f32 = 32.;
}

/// Motion durations. The web's two (`--z-motion-fast` 120 ms,
/// `--z-motion-base` 220 ms) and the waits screens repeat (hover intent,
/// "Copied" feedback, toasts). Reduced motion and per-area speed stay in
/// `ui::kit::motion`; these are the raw values.
pub mod motion {
    use std::time::Duration;

    /// `--z-motion-fast`: presses, hovers, small fades
    pub const FAST: Duration = Duration::from_millis(120);
    /// `--z-motion-base`: enter/exit of menus, sheets, dialogs
    pub const BASE: Duration = Duration::from_millis(220);
    /// slower moves (lists settling, big panels)
    pub const SLOW: Duration = Duration::from_millis(300);
    /// a click outside that just closed something (no reopen inside it),
    /// hover intent before a card or preview opens
    pub const INTENT: Duration = Duration::from_millis(250);
    /// tooltips and previews that wait for a resting pointer
    pub const REST: Duration = Duration::from_millis(700);
    /// short feedback that goes by itself ("Copied", a check mark)
    pub const FEEDBACK: Duration = Duration::from_millis(1500);
    /// longest a reduced-motion transition may take
    pub const REDUCED_MAX: Duration = Duration::from_millis(120);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scales_grow() {
        let r = [
            radius::XS,
            radius::SM,
            radius::MD,
            radius::LG,
            radius::XL,
            radius::XXL,
            radius::CARD,
            radius::PILL,
        ];
        assert!(r.windows(2).all(|w| w[0] < w[1]));
        let s = [
            space::XXS,
            space::XS,
            space::SM,
            space::MD,
            space::MD_PLUS,
            space::LG,
            space::LG_PLUS,
            space::XL,
            space::XL_PLUS,
            space::XXL,
            space::XXXL,
        ];
        assert!(s.windows(2).all(|w| w[0] < w[1]));
        // the web's values, kept in step with Tokens and kit::motion
        assert_eq!(radius::PILL, super::super::tokens::Tokens::RADIUS_PILL);
        assert_eq!(radius::CARD, super::super::tokens::Tokens::RADIUS_LG);
        assert_eq!(
            motion::FAST.as_millis() as u64,
            super::super::tokens::Tokens::MOTION_FAST_MS
        );
        assert_eq!(
            motion::BASE.as_millis() as u64,
            super::super::tokens::Tokens::MOTION_BASE_MS
        );
    }
}

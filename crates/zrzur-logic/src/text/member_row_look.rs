//! Port of `src/interface/channels/text/memberRowLook.ts` (the values; the
//! drawing is the app's): a member list row, the one look shared by the
//! server's member list and the Designs previews. The words on a nameplate
//! follow [`super::plate_ink`].

/// `--z-member-row-height` fallback: two-line rows (name and status)
pub const MEMBER_ROW_HEIGHT: f32 = 44.0;

/// The nameplate fills the row's hover box: 8 px in from each side
/// (`insetInlineStart`/`End`), the row's full height
pub const NAMEPLATE_INSET: f32 = 8.0;

/// The nameplate's rounding: `var(--z-shape-chip, var(--z-radius-sm, 6px))`
/// (the last fallback here; the app uses its theme's chip radius when set)
pub const NAMEPLATE_RADIUS_FALLBACK: f32 = 6.0;

/// `--z-plate-ink` fallback: the words on a plate
pub const PLATE_INK_FALLBACK: &str = "#fff";

/// `--z-plate-ink-halo` fallback: two shadows, (x, y, blur, rgb, alpha)
pub const PLATE_INK_HALO_FALLBACK: [(f32, f32, f32, u32, f32); 2] = [
    (0.0, 0.0, 2.0, 0x000000, 0.6),
    (0.0, 1.0, 4.0, 0x000000, 0.7),
];

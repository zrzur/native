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

/// `drawnBox`: the box of an image's visible pixels (alpha above a faint
/// trace), as fractions of the image: (left, top, right, bottom), the
/// right and bottom just past the last drawn pixel. `pixels` holds four
/// bytes a pixel with the alpha last (RGBA or BGRA). None when nothing is
/// drawn (the web then stretches the art whole).
pub fn drawn_box(pixels: &[u8], width: usize, height: usize) -> Option<[f32; 4]> {
    if width == 0 || height == 0 || pixels.len() < width * height * 4 {
        return None;
    }
    let (mut min_x, mut min_y, mut max_x, mut max_y) = (width, height, 0usize, 0usize);
    let mut any = false;
    for y in 0..height {
        let row = &pixels[y * width * 4..(y + 1) * width * 4];
        for x in 0..width {
            if row[x * 4 + 3] > 12 {
                any = true;
                min_x = min_x.min(x);
                max_x = max_x.max(x);
                min_y = min_y.min(y);
                max_y = max_y.max(y);
            }
        }
    }
    any.then(|| {
        let (w, h) = (width as f32, height as f32);
        [
            min_x as f32 / w,
            min_y as f32 / h,
            (max_x + 1) as f32 / w,
            (max_y + 1) as f32 / h,
        ]
    })
}

/// `fitRow`: a nameplate in a member row `row_w` x `row_h`, never stretched
/// out of shape: the drawing (`drawn`, from [`drawn_box`]) is scaled to the
/// row's height and held to the row's end; what is left over at the start
/// runs under the avatar. `aspect` is the image's width / height. Returns
/// the whole image's box in the row: (x, y, width, height), left to right
/// (right to left the art is mirrored whole, see [`mirror_x`]).
pub fn fit_row(drawn: [f32; 4], aspect: f32, row_w: f32, row_h: f32) -> (f32, f32, f32, f32) {
    let [_, top, right, bottom] = drawn;
    let h = row_h / (bottom - top).max(f32::EPSILON);
    let w = h * aspect;
    (row_w - w * right, -h * top, w, h)
}

/// The art's box mirrored in a row `row_w` wide (right to left the whole
/// plate is turned over: decorations.css `.z-plate:dir(rtl)::before`)
pub fn mirror_x(x: f32, w: f32, row_w: f32) -> f32 {
    row_w - (x + w)
}

/// `--z-plate-fade`: how much of the art shows across the row (0 at the
/// start .. 1 from the middle on), as (where 0..1, alpha) stops
pub const PLATE_FADE: [(f32, f32); 9] = [
    (0.0, 0.02),
    (0.0625, 0.02),
    (0.125, 0.04),
    (0.1875, 0.08),
    (0.25, 0.15),
    (0.3125, 0.27),
    (0.375, 0.45),
    (0.4375, 0.7),
    (0.5, 1.0),
];

/// The fade on this page: a little later than the web's, so that the art is
/// faint under an ordinary name (one written in grey over a bright plate was
/// lost). On a light page the names are dark and most plates are too: the
/// art comes in a third later.
pub fn plate_fade(light: bool) -> [(f32, f32); 9] {
    let stretch = if light { 1.36 } else { 1.2 };
    PLATE_FADE.map(|(at, alpha)| (at * stretch, alpha))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_art_keeps_off_the_name() {
        let dark = plate_fade(false);
        assert!(dark.iter().filter(|s| s.0 <= 1. / 3.).all(|s| s.1 <= 0.27));
        assert!(dark[8].0 <= 0.6 && dark[8].1 == 1.0);
        let light = plate_fade(true);
        // a third of the row: hardly any art yet; whole before the end
        assert!(light.iter().filter(|s| s.0 <= 1. / 3.).all(|s| s.1 <= 0.15));
        assert!(light[8].0 < 0.7 && light[8].1 == 1.0);
    }

    #[test]
    fn the_drawn_box_leaves_the_empty_margin_out() {
        // 4 x 2, one drawn pixel at (2, 1)
        let mut px = vec![0u8; 4 * 2 * 4];
        px[(1 * 4 + 2) * 4 + 3] = 255;
        assert_eq!(drawn_box(&px, 4, 2), Some([0.5, 0.5, 0.75, 1.0]));
        assert_eq!(drawn_box(&vec![0u8; 32], 4, 2), None);
        // a faint trace is not drawing
        px[3] = 12;
        assert_eq!(drawn_box(&px, 4, 2), Some([0.5, 0.5, 0.75, 1.0]));
    }

    #[test]
    fn the_plate_is_held_to_the_rows_end_at_its_height() {
        // the whole 448 x 84 image drawn: scaled to 44 high, right on the end
        let (x, y, w, h) = fit_row([0., 0., 1., 1.], 448. / 84., 224., 44.);
        assert!((h - 44.).abs() < 1e-3 && (w - 234.666).abs() < 1e-2);
        assert!((x + w - 224.).abs() < 1e-3 && y == 0.);
        // a margin above and to the right: the drawing fills the height
        let (x, y, w, h) = fit_row([0., 0.25, 0.5, 0.75], 4., 200., 40.);
        assert!((h - 80.).abs() < 1e-3 && (y + 20.).abs() < 1e-3);
        assert!((x + w * 0.5 - 200.).abs() < 1e-3);
        assert_eq!(mirror_x(10., 50., 100.), 40.);
    }
}

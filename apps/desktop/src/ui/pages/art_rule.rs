//! (lane events, Maher 2026-12-15) Events and tournaments need their art,
//! like a Discover listing (K34): a tournament its game picture, an event its
//! cover. The checklist in the create/edit forms, and the drawn fallback for
//! items made before the rule (the web's `GameArt` `[data-initials]` mark and
//! `gameBanner`): the game's own hue and its short name, never a generic
//! icon in a box.

use gpui::{AnyElement, FontWeight, Hsla, IntoElement, ParentElement, Styled, div, hsla, linear_color_stop, linear_gradient, px};
use gpui_component::v_flex;

use crate::ui::home_kit::{hrow, tok};

/// `KNOWN` of `GameArt.tsx`: the short name players use and the game's hue
const KNOWN: &[(&str, &str, f32)] = &[
    ("league of legends", "LoL", 212.),
    ("counter strike 2", "CS2", 32.),
    ("cs2", "CS2", 32.),
    ("counter strike", "CS", 32.),
    ("valorant", "VAL", 12.),
    ("rocket league", "RL", 236.),
    ("dota 2", "DOTA", 12.),
    ("fortnite", "FN", 262.),
    ("apex legends", "APEX", 12.),
    ("overwatch 2", "OW2", 32.),
    ("call of duty", "CoD", 148.),
    ("ea sports fc", "FC", 148.),
    ("ea sports fc 25", "FC25", 148.),
    ("pubg", "PUBG", 32.),
    ("pubg mobile", "PUBG", 32.),
    ("minecraft", "MC", 148.),
    ("free fire", "FF", 32.),
    ("street fighter 6", "SF6", 328.),
    ("tekken 8", "T8", 12.),
    ("mobile legends", "MLBB", 212.),
    ("clash royale", "CR", 212.),
    ("brawl stars", "BS", 32.),
    ("rainbow six siege", "R6", 236.),
    ("chess", "CH", 184.),
];

/// `normal`: lower case, runs of space / `:_-` as one space
fn normal(name: &str) -> String {
    let mut out = String::new();
    let mut gap = false;
    for c in name.trim().to_lowercase().chars() {
        if c.is_whitespace() || ":_-".contains(c) {
            gap = true;
        } else {
            if gap && !out.is_empty() {
                out.push(' ');
            }
            gap = false;
            out.push(c);
        }
    }
    out
}

fn known(name: &str) -> Option<(&'static str, f32)> {
    let key = normal(name);
    KNOWN.iter().find(|(k, _, _)| *k == key).map(|(_, s, h)| (*s, *h))
}

/// `gameHue`: the game's own hue when well known, else the curated one
pub fn hue(name: &str) -> f32 {
    known(name).map(|(_, h)| h).unwrap_or_else(|| crate::ui::pages::tournaments::data::game_hue(name))
}

/// `gameInitials`: the known short name, else up to two letters
pub fn initials(name: &str) -> String {
    known(name)
        .map(|(s, _)| s.to_owned())
        .unwrap_or_else(|| crate::ui::pages::tournaments::data::game_initials(name))
}

fn hsl(h: f32, s: f32, l: f32, a: f32) -> Hsla {
    hsla((h.rem_euclid(360.)) / 360., s, l, a)
}

/// `Mark[data-initials]`: a deep tone of the hue from the top corner, a
/// faint inner ring, the short name in a light tone of the same hue
pub fn initials_mark(name: &str, size: f32, radius: f32) -> AnyElement {
    let h = hue(name);
    let letters = initials(name);
    let font = (size * if letters.chars().count() > 2 { 0.28 } else { 0.36 }).round().max(9.);
    div()
        .flex_none()
        .size(px(size))
        .rounded(px(radius))
        .overflow_hidden()
        .flex()
        .items_center()
        .justify_center()
        .bg(linear_gradient(145., linear_color_stop(hsl(h, 0.48, 0.38, 1.), 0.), linear_color_stop(hsl(h, 0.44, 0.22, 1.), 1.)))
        .border_1()
        .border_color(hsl(h, 0.70, 0.80, 0.18))
        .text_size(px(font))
        .line_height(px(font))
        .font_weight(FontWeight::BOLD)
        .text_color(hsl(h, 0.70, 0.92, 1.))
        .child(letters)
        .into_any_element()
}

/// `gameBanner`: two stops of the game's hue, for a band without a picture
pub fn banner_fill(name: &str) -> gpui::Background {
    let h = hue(name);
    linear_gradient(135., linear_color_stop(hsl(h, 0.46, 0.32, 1.), 0.), linear_color_stop(hsl(h + 24., 0.42, 0.17, 1.), 1.))
}

/// The checklist under a form: "Required", then one row per piece of art, a
/// small dot (success / danger) before its name and "Added" / "Missing" at
/// the end (the Discover listing's own rows and words)
pub fn checklist(rows: &[(String, bool)]) -> gpui::Div {
    let ctx = crate::ui::discover_listing::LISTING_CTX;
    let mut list = v_flex().gap(px(6.));
    for (label, ok) in rows {
        list = list.child(
            hrow()
                .w_full()
                .items_center()
                .gap(px(10.))
                .child(div().flex_none().size(px(8.)).rounded_full().bg(if *ok { tok::success() } else { tok::danger() }))
                .child(crate::ui::home_kit::auto_dir(label).text_size(px(14.)).line_height(px(20.)).text_color(tok::fg_primary()))
                .child(div().flex_1())
                .child(
                    div()
                        .text_size(px(13.))
                        .line_height(px(18.))
                        .text_color(if *ok { tok::fg_muted() } else { tok::danger() })
                        .child(zrzur_i18n::t_ctx(ctx, if *ok { "Added" } else { "Missing" }).into_owned()),
                ),
        );
    }
    v_flex()
        .w_full()
        .gap(px(8.))
        .child(
            crate::ui::home_kit::start(div())
                .text_size(px(12.))
                .line_height(px(16.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(tok::fg_secondary())
                .child(zrzur_i18n::t("Required").into_owned()),
        )
        .child(list)
}

#[cfg(test)]
mod test {
    #[test]
    fn known_names() {
        assert_eq!(super::initials("Chess"), "CH");
        assert_eq!(super::initials("counter-strike 2"), "CS2");
        assert_eq!(super::hue("Valorant"), 12.);
    }
}

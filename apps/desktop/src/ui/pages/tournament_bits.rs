//! (lane pagesx) Small tournament parts: `EntryStamp.tsx` (where you stand,
//! an ink stamp pressed onto the game's picture) and `EntryPicture.tsx`
//! (an entry's picture, the same everywhere in a tournament).
//!
//! GPUI turns only SVG pictures, so the stamp stands straight (the web
//! tilts it -8deg, the champion's -10deg); it is pressed in with a fade
//! and a small drop instead of the scale.

use std::time::Duration;

use gpui::{
    Animation, AnimationExt as _, AnyElement, BoxShadow, FontWeight, Hsla, IntoElement, ParentElement, Styled, div,
    point, prelude::FluentBuilder, px,
};
use serde_json::Value;
use zrzur_i18n::{t, t_ctx};

use super::tournaments::data;
use crate::state::AppState;
use crate::ui::home_kit::{hrow, tok};

const GOLD: u32 = 0xf5c542;

/// `EntryStamp`: nothing for someone who is not in it.
pub fn entry_stamp(tournament: &Value, entry: Option<&Value>, still: bool) -> Option<AnyElement> {
    let entry = entry?;
    let status = data::s(entry, "status").unwrap_or_default();
    let champion = data::status(tournament) == "Finished" && data::s(tournament, "champion") == Some(data::id(entry));
    let gold: Hsla = gpui::rgb(GOLD).into();
    let (glyph, label, color): (Option<(&str, f32)>, String, Hsla) = if champion {
        (Some(("crown", 16.)), t("Champion").into_owned(), gold)
    } else {
        match status {
            "CheckedIn" => (Some(("flag", 15.)), t_ctx("tournament entry", "Checked in").into_owned(), tok::success()),
            "Registered" => (Some(("ticket", 15.)), t("You're in").into_owned(), tok::accent_text()),
            "Pending" => (None, t_ctx("tournament entry", "Waiting for approval").into_owned(), tok::warning()),
            "Waitlisted" => (None, t("On the waiting list").into_owned(), tok::warning()),
            "Eliminated" => (None, t_ctx("tournament entry", "Eliminated").into_owned(), tok::fg_secondary()),
            _ => return None,
        }
    };
    let mut shadow = vec![BoxShadow {
        color: gpui::black().opacity(0.3),
        offset: point(px(0.), px(6.)),
        blur_radius: px(14.),
        spread_radius: px(0.),
        inset: false,
    }];
    if champion {
        shadow.push(BoxShadow { color: gold.opacity(0.35), offset: point(px(0.), px(0.)), blur_radius: px(18.), spread_radius: px(0.), inset: false });
    }
    let rtl = crate::ui::is_rtl();
    // `Ink`: a double ring of ink on the box colour
    let ink = hrow()
        .absolute()
        .bottom(px(-14.))
        .when(!rtl, |d| d.right(px(-26.)))
        .when(rtl, |d| d.left(px(-26.)))
        .items_center()
        .gap(px(6.))
        .min_h(px(30.))
        .pl(px(10.))
        .pr(px(12.))
        .rounded(px(8.))
        .border_2()
        .border_color(color)
        .bg(tok::box_bg())
        .shadow(shadow)
        .text_size(px(13.))
        .line_height(px(18.))
        .font_weight(FontWeight::EXTRA_BOLD)
        .whitespace_nowrap()
        .text_color(color)
        // the inner ring: 2 px of box colour, then 1 px of ink at 55%
        .child(div().absolute().top(px(2.)).bottom(px(2.)).left(px(2.)).right(px(2.)).rounded(px(5.)).border_1().border_color(color.opacity(if champion { 0.6 } else { 0.55 })))
        .when_some(glyph, |d, (g, size)| d.child(crate::ui::menus::icons::icon(g, size, color)))
        .child(label);
    Some(if still {
        ink.into_any_element()
    } else {
        // `zStamp` 420 ms cubic-bezier(.2,1.4,.4,1)
        ink.with_animation(
            "entry-stamp",
            Animation::new(Duration::from_millis(420)).with_easing(crate::ui::kit::motion::cubic_bezier(0.2, 1.4, 0.4, 1.)),
            |el, d| el.opacity(d.clamp(0., 1.)).mb(px(8. * (1. - d))),
        )
        .into_any_element()
    })
}

/// `entryPictureUrl`: the player's avatar (or their default face), the
/// team's logo, else a face of the team's name. Never empty for an entry.
pub fn entry_picture_url(s: &AppState, entry: &Value, team_size: i64) -> String {
    let name = data::s(entry, "name").unwrap_or_default();
    let sample = || crate::ui::avatar::default_avatar_for(name);
    if data::s(entry, "team").is_some() {
        let media = s.config.as_ref().and_then(|c| c.files_url());
        return match (media, data::s(entry, "team_logo")) {
            (Some(m), Some(logo)) => format!("{m}/icons/{logo}"),
            _ => sample(),
        };
    }
    if team_size > 1 {
        return sample();
    }
    let captain = data::s(entry, "captain").unwrap_or_default();
    crate::ui::avatar::user_avatar(s, captain, None).unwrap_or_else(|| crate::ui::avatar::default_avatar_for(captain))
}

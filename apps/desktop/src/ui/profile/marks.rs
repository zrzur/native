//! Small marks other views put beside a name (`features/profiles/OfficialLabel.tsx`,
//! `ServerStatusBadges.tsx`, `badges/BadgeMark.tsx` `BadgeTag`).

use gpui::{AnyElement, FontWeight, IntoElement, ParentElement, Styled, div, px};
use zrzur_i18n::t;

use super::badges;
use crate::ui::menus::icons;

/// `BadgeTag`: a 20 px pill on the button surface (`--z-btn-surface-bg`, its
/// border), primary text 12/600, 4 px apart and in from the sides
fn badge_tag(icon: &'static str, label: String) -> gpui::Div {
    let fg = crate::ui::frame::tok::fg_primary();
    crate::ui::kit::hrow()
        .flex_shrink_0()
        .items_center()
        .gap(px(4.))
        .h(px(20.))
        .px(px(4.))
        .rounded(px(8.))
        .bg(gpui::linear_gradient(
            180.,
            gpui::linear_color_stop(crate::ui::frame::tok::current().btn_surface_bg.top, 0.),
            gpui::linear_color_stop(crate::ui::frame::tok::current().btn_surface_bg.bottom, 1.),
        ))
        .border_1()
        .border_color(crate::ui::settings::parts::btn_border())
        .text_color(fg)
        .text_size(px(12.))
        .line_height(px(12.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(icons::icon(icon, 12., fg))
        .child(div().child(label))
}

/// `OfficialLabel`: marks an official account next to its name (messages,
/// the conversation header)
pub fn official_label() -> AnyElement {
    badge_tag("shield-check", t("Official").into_owned()).into_any_element()
}

/// The one mark of a server's trusted flags (`listingBadge`): Zrzur's own
/// official mark for an official server (flag 1), else the verified seal
/// (flag 2). Never both: an official server that is also verified shows the
/// official mark only.
pub fn server_mark_id(flags: u32) -> Option<&'static str> {
    if flags & 1 != 0 {
        Some("server_official")
    } else if flags & 2 != 0 {
        Some("server_verified")
    } else {
        None
    }
}

/// `ServerStatusBadges`: the server's one trusted mark ([`server_mark_id`])
pub fn server_status_badges(flags: u32, size: f32, key: &str) -> Option<AnyElement> {
    let ids: Vec<&str> = server_mark_id(flags).into_iter().collect();
    if ids.is_empty() {
        return None;
    }
    Some(
        crate::ui::kit::hrow()
            .flex_none()
            .gap(px(4.))
            .children(
                ids.into_iter()
                    .filter_map(|id| badges::mark_hover(id, size, key)),
            )
            .into_any_element(),
    )
}

/// `BotLabel`: the filled `BadgeTag` (16 high, 5 in, 3 apart, radius 4, the
/// Zrzur colour `--z-btn-primary-bg` with `--z-on-accent`, 11/700, capitals
/// in Latin scripts). Verified: a check inside and the `bot_verified` tip;
/// official: "Official bot" with the shield.
pub fn bot_label(official: bool, verified: bool, key: &str) -> AnyElement {
    let tk = crate::ui::frame::tok::current();
    let (fill, fg, ring) = (tk.accent_fill, tk.on_accent, tk.focus);
    let (label, icon) = if official {
        (t("Official bot"), Some("shield-check"))
    } else if verified {
        (t("Bot"), Some("check"))
    } else {
        (t("Bot"), None)
    };
    let tag = crate::ui::kit::hrow()
        .flex_shrink_0()
        .items_center()
        .gap(px(3.))
        .h(px(16.))
        .px(px(5.))
        .rounded(px(4.))
        .bg(fill)
        .text_color(fg)
        .text_size(px(11.))
        .line_height(px(11.))
        .font_weight(FontWeight::BOLD)
        .children(icon.map(|i| icons::icon(i, 11., fg)))
        .child(div().child(label.to_uppercase()));
    if verified && !official {
        use gpui::{InteractiveElement as _, StatefulInteractiveElement as _};
        div()
            .id(gpui::SharedString::from(format!("bot-verified-{key}")))
            .flex()
            .flex_shrink_0()
            .tooltip(badges::tip("bot_verified"))
            // `tabindex="0"`: a Tab stop with the focus ring
            .tab_index(0)
            .rounded(px(4.))
            .focus_visible(move |s| s.shadow(crate::ui::kit::surface::focus_ring(ring)))
            .child(tag)
            .into_any_element()
    } else {
        tag.into_any_element()
    }
}

/// `ServerTag userId`: the server tag a person wears, after their name (the
/// pill of `settings/server/server_tag.rs`); pressing it opens the server's
/// card (`ServerTagCard`), below its start. Nothing while they wear none.
pub fn server_tag(
    state: &gpui::Entity<crate::state::AppState>,
    p: &crate::theme::Palette,
    user: &zrzur_core::models::User,
    key: &str,
) -> Option<AnyElement> {
    server_tag_in(state, p.fg_primary, user, key)
}

/// (lane profile) [`server_tag`] in a given ink (a themed profile's own)
pub fn server_tag_in(
    state: &gpui::Entity<crate::state::AppState>,
    ink: gpui::Hsla,
    user: &zrzur_core::models::User,
    key: &str,
) -> Option<AnyElement> {
    use gpui::{InteractiveElement as _, StatefulInteractiveElement as _};
    let worn = user.server_tag.as_ref().filter(|w| !w.tag.is_empty())?;
    let look = crate::ui::settings::server::server_tag::Look {
        tag: worn.tag.clone(),
        badge: worn.badge.clone(),
        colour: worn.colour.clone(),
    };
    let (st, sid) = (state.clone(), worn.server.clone());
    let hover = ink.opacity(0.13);
    let ring = crate::ui::frame::tok::current().focus;
    Some(
        div()
            .id(gpui::SharedString::from(format!(
                "server-tag-{key}-{}",
                user.id
            )))
            .flex_none()
            .rounded(px(6.))
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            // a button: a Tab stop with the focus ring
            .tab_index(0)
            .focus_visible(move |s| s.shadow(crate::ui::kit::surface::focus_ring(ring)))
            .on_click(move |ev, window, cx| {
                cx.stop_propagation();
                super::server_card::open(&st, &sid, ev.position(), window, cx);
            })
            .child(crate::ui::settings::server::server_tag::pill_in(ink, &look))
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::server_mark_id;
    use crate::ui::discover::Listing;
    use crate::ui::discover_parts::listing_badge;

    #[test]
    fn one_server_mark_official_wins() {
        assert_eq!(server_mark_id(0), None);
        assert_eq!(server_mark_id(1), Some("server_official"));
        assert_eq!(server_mark_id(2), Some("server_verified"));
        assert_eq!(server_mark_id(3), Some("server_official"));
        assert_eq!(server_mark_id(4), None);
    }

    #[test]
    fn discover_reads_official_from_bit_one() {
        let l = |flags: i64| {
            Listing::from(
                &serde_json::json!({"_id": "s", "name": "n", "flags": flags}),
                false,
            )
            .unwrap()
        };
        assert_eq!(listing_badge(&l(1)), Some("server_official"));
        assert_eq!(listing_badge(&l(2)), Some("server_verified"));
        assert_eq!(listing_badge(&l(3)), Some("server_official"));
        assert_eq!(listing_badge(&l(0)), None);
    }
}

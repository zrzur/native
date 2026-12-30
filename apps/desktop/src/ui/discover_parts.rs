//! (lane discover) The parts Discover's browse page draws, ported 1:1 from
//! `src/interface/Discover.tsx` (Section, Skeletons, PromoteSlot, Owners,
//! the Base tokens) and `components/app/interface/discover/` (`Cards.tsx`
//! ListingCard, MarkPill, PrimaryButton; `palette.ts` paletteTokens;
//! `Hero.tsx`; `find.ts`; `plainText.ts`).

use std::rc::Rc;

use gpui::{
    AnyElement, App, Background, FontWeight, Hsla, InteractiveElement, IntoElement, ObjectFit,
    ParentElement, SharedString, StatefulInteractiveElement, Styled, StyledImage, Window, div, img,
    prelude::FluentBuilder, px,
};
use gpui_component::v_flex;
use zrzur_i18n::t;

use super::discover::Listing;
use super::home_kit::{self as kit, hrow, icon};

/// `paletteTokens` (palette.ts) and Discover's `Base` overrides, from the
/// theme in effect.
pub mod dz {
    use gpui::{Background, Hsla, linear_color_stop, linear_gradient};

    use crate::ui::frame::{mix, tok::current};

    /// `--dz-page` = `--z-bg-frame`
    pub fn page() -> Hsla {
        current().bg_frame
    }
    /// `--dz-glass` = `--z-bg-floating`: the plate under a pill on art
    pub fn glass() -> Hsla {
        current().bg_floating
    }
    /// `--dz-glass-fill` = `--z-bg-sidebar`
    pub fn glass_fill() -> Hsla {
        current().bg_sidebar
    }
    /// `--dz-glass-hover`: sidebar 90% with the text colour
    pub fn glass_hover() -> Hsla {
        let t = current();
        // a light page: the chosen row's blue, not a grey of the text
        if t.dark { mix(t.bg_sidebar, t.fg_primary, 0.9) } else { t.nav_selected }
    }
    /// `--dz-edge` = `--z-nav-selected`
    pub fn edge() -> Hsla {
        current().nav_selected
    }
    /// `--dz-mark` = `--z-fg-secondary`
    pub fn mark() -> Hsla {
        current().fg_secondary
    }
    /// `--dz-on-art`: words on the dark art, in every theme
    pub fn on_art() -> Hsla {
        crate::ui::home_kit::tok::hex(0xF7F8FC)
    }
    /// Discover's `--z-card-bg`: linear-gradient(180deg, #151623, #12131E)
    /// in a light theme its own box (dark words stood on the dark card)
    pub fn card_bg() -> Background {
        if !current().dark {
            return current().card_solid.into();
        }
        use crate::ui::home_kit::tok::hex;
        linear_gradient(
            180.,
            linear_color_stop(hex(0x151623), 0.),
            linear_color_stop(hex(0x12131E), 1.),
        )
    }
    /// Discover's `--z-card-border`: rgb(160 170 255 / 0.08)
    pub fn card_border() -> Hsla {
        if !current().dark {
            return current().card_border;
        }
        crate::ui::home_kit::tok::rgba(160, 170, 255, 0.08)
    }
}

/// `_phone`: `(max-width: 600px)` of the window.
pub fn phone(window: &Window) -> bool {
    f32::from(window.viewport_size().width) <= 600.
}

/// `PrimaryButton`'s looks.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Look {
    Primary,
    Secondary,
}

/// `PrimaryButton` (Cards.tsx): 32 high (`data-size=large` 40), padding 12
/// (18), 14/500, radius `--z-shape-button`; secondary on the surface
/// colours; disabled at 60%. Phones: at least 44 high, padding 16.
pub fn primary_button(
    id: impl Into<gpui::ElementId>,
    label: impl Into<SharedString>,
    look: Look,
    large: bool,
    disabled: bool,
    window: &Window,
) -> gpui::Stateful<gpui::Div> {
    let tk = crate::ui::frame::tok::current();
    let phone = phone(window);
    use crate::ui::kit::presence::{Curve, lerp_color, lerp_paint, touch_layer, touch_sensor};
    let flat = |c: Hsla| crate::theme::tokens::Paint::vertical(c, c);
    let (bg, hover, border, hover_border, fg) =
        match look {
            Look::Primary => (
                flat(tk.accent_fill),
                flat(tk.accent_hover),
                gpui::transparent_black(),
                gpui::transparent_black(),
                tk.on_accent,
            ),
            Look::Secondary => (
                tk.btn_surface_bg,
                tk.btn_surface_hover,
                tk.btn_surface_border,
                tk.btn_outline_border,
                tk.fg_primary,
            ),
        };
    let focus = tk.focus;
    let radius = tk.shape_button();
    let id: gpui::ElementId = id.into();
    let key = SharedString::from(format!("discover-btn-{id:?}"));
    // `transition: background-color 0.12s ease`: the ground and the edge
    // are a layer under the words, eased by the pointer
    let ground = touch_layer(key.clone(), 120, Curve::Ease, move |t| {
        let t = if disabled { 0. } else { t };
        div()
            .absolute()
            .inset_0()
            .rounded(px(radius))
            .border_1()
            .border_color(lerp_color(border, hover_border, t))
            .bg(Background::from(lerp_paint(bg, hover, t)))
            .into_any_element()
    });
    hrow()
        .id(id)
        .flex_none()
        .h(px(if large { 40. } else { 32. }))
        .when(phone, |d| d.min_h(px(44.)))
        .px(px(if phone {
            16.
        } else if large {
            18.
        } else {
            12.
        }))
        .gap(px(6.))
        .items_center()
        .justify_center()
        .rounded(px(tk.shape_button()))
        .child(ground)
        .text_size(px(14.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(fg)
        .whitespace_nowrap()
        .when(disabled, |d| d.opacity(0.6))
        .relative()
        .when(!disabled, move |d| {
            d.cursor_pointer()
                // `:active`: translateY(0.5px) (the 0.985 scale is under a
                // pixel at these sizes)
                .active(|d| d.top(px(0.5)))
        })
        .tab_index(0)
        .focus_visible(move |d| d.shadow(crate::ui::kit::surface::focus_ring(focus)))
        .child(div().relative().child(label.into()))
        .child(touch_sensor(key))
}

/// `Section`: a heading (18/26 700, a 20 px icon in `--dz-mark`), "See all"
/// at its end, then the body. 16 above, 8 between.
pub fn section(
    icon_name: &'static str,
    title: String,
    more: Option<AnyElement>,
    body: AnyElement,
) -> gpui::Div {
    v_flex()
        .gap(px(8.))
        .mt(px(16.))
        .child(
            hrow()
                .items_center()
                .justify_between()
                .gap(px(16.))
                .child(
                    hrow()
                        .min_w_0()
                        .gap(px(8.))
                        .items_center()
                        .text_size(px(18.))
                        .line_height(px(26.))
                        .font_weight(FontWeight::BOLD)
                        .child(icon(icon_name, 20., dz::mark()))
                        .child(crate::ui::dir_text::says_line(title)),
                )
                .children(more),
        )
        .child(body)
}

/// `SeeAll`: 32 high (phones 44), padding 8, 13/500 in `--dz-mark`, a 16 px
/// caret; underlined on hover.
pub fn see_all(
    id: &'static str,
    window: &Window,
    on: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    let tk = crate::ui::frame::tok::current();
    hrow()
        .id(id)
        .flex_none()
        .h(px(if phone(window) { 44. } else { 32. }))
        .px(px(8.))
        .gap(px(4.))
        .items_center()
        .rounded(px(tk.shape_button()))
        .cursor_pointer()
        .text_size(px(13.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(dz::mark())
        .hover(|d| d.underline())
        .on_click(move |_, window, cx| on(window, cx))
        .child(t("See all").into_owned())
        .child(icon("caret-right", 16., dz::mark()))
        .into_any_element()
}

/// The wall (`Rows`): `columns` equal cells a row, gap 8, every cell of a
/// row as tall as the tallest; rows in the page's direction (a CSS grid
/// fills right to left in Arabic, GPUI's does not, so the rows are drawn
/// as mirrored flex rows). The last row keeps its empty cells.
pub fn rows(columns: u16) -> Wall {
    Wall {
        columns: columns.max(1) as usize,
        items: Vec::new(),
    }
}

#[derive(IntoElement)]
pub struct Wall {
    columns: usize,
    items: Vec<AnyElement>,
}

impl Wall {
    pub fn child(mut self, item: impl IntoElement) -> Self {
        self.items.push(item.into_any_element());
        self
    }
    pub fn children(mut self, items: impl IntoIterator<Item = impl IntoElement>) -> Self {
        self.items
            .extend(items.into_iter().map(IntoElement::into_any_element));
        self
    }
}

impl gpui::RenderOnce for Wall {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let rtl = super::is_rtl();
        let mut wall = v_flex().w_full().gap(px(8.));
        let mut items = self.items.into_iter().peekable();
        while items.peek().is_some() {
            let mut row = div()
                .flex()
                .flex_row()
                .when(rtl, |d| d.flex_row_reverse())
                .w_full()
                .gap(px(8.));
            for _ in 0..self.columns {
                let cell = div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .flex_basis(px(0.))
                    .min_w_0();
                row = row.child(match items.next() {
                    Some(item) => cell.child(item),
                    None => cell,
                });
            }
            wall = wall.child(row);
        }
        wall
    }
}

/// `--card-h`: 360, nothing on a phone (one card a row).
pub fn card_h(window: &Window) -> f32 {
    if phone(window) { 0. } else { 360. }
}

/// `Skeletons`: the shape of a card (its banner, then a quiet body).
pub fn skeletons(count: usize, window: &Window) -> Vec<AnyElement> {
    let tk = crate::ui::frame::tok::current();
    let h = card_h(window);
    (0..count)
        .map(|_| {
            v_flex()
                .h(px(h))
                .overflow_hidden()
                .rounded(px(tk.shape_card()))
                .border_1()
                .border_color(dz::edge())
                .bg(dz::card_bg())
                .child(div().flex_none().h(px(100f32.min(h))).rounded_t(px(tk.shape_card() - 1.)).bg(dz::glass_hover()))
                .into_any_element()
        })
        .collect()
}

/// `useTierName`
fn tier_name(kind: &str) -> String {
    match kind {
        "Boost" => t("Promoted").into_owned(),
        "SuperBoost" => t("Spotlight").into_owned(),
        "MegaBoost" => t("Headline").into_owned(),
        "TopRow" => t("Top row").into_owned(),
        other => other.to_owned(),
    }
}

/// `listingMark`: the paid or hand-picked mark, strongest first.
pub fn listing_mark(item: &Listing) -> Option<&'static str> {
    if item.promoted {
        Some("promoted")
    } else {
        match item.boost.as_deref() {
            Some("MegaBoost") => Some("headline"),
            Some("SuperBoost") => Some("spotlight"),
            Some(_) => Some("boosted"),
            None if item.featured => Some("picked"),
            None => None,
        }
    }
}

/// `isPaidListing`
pub fn is_paid(item: &Listing) -> bool {
    listing_mark(item).is_some_and(|m| m != "picked")
}

/// `listingBadge`: the official mark or the verified seal (servers only).
pub fn listing_badge(item: &Listing) -> Option<&'static str> {
    if item.bot || (!item.verified && !item.official) {
        return None;
    }
    Some(if item.official {
        "server_official"
    } else {
        "server_verified"
    })
}

/// `Pill`: 24 high, padding 8, 12/700 on a solid plate (`--dz-glass`) with
/// a thin edge; paid places get the accent's edge, the headline the
/// premium fill (on Discover the accent's fill).
pub(crate) fn pill(tone: &str, icon_name: &'static str, label: String) -> AnyElement {
    let tk = crate::ui::frame::tok::current();
    let (bg, border, fg, ic) = match tone {
        "paid" => (dz::glass(), tk.accent, tk.fg_primary, tk.fg_primary),
        "headline" => (
            tk.accent_fill,
            gpui::transparent_black(),
            tk.on_accent,
            tk.on_accent,
        ),
        _ => (dz::glass(), dz::edge(), tk.fg_primary, tk.fg_secondary),
    };
    hrow()
        .flex_none()
        .h(px(24.))
        .px(px(8.))
        .gap(px(4.))
        .items_center()
        .rounded(px(999.))
        .border_1()
        .border_color(border)
        .bg(bg)
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .text_color(fg)
        .whitespace_nowrap()
        .child(icon(icon_name, 12., ic))
        .child(crate::ui::dir_text::says_line(label))
        .into_any_element()
}

/// `MarkPill`: the mark's pill, then "Ad" for a paid place.
pub fn mark_pill(item: &Listing) -> Option<AnyElement> {
    let mark = listing_mark(item)?;
    let pill = match mark {
        "promoted" => pill("paid", "megaphone", tier_name("TopRow")),
        "headline" => pill("headline", "lightning", tier_name("MegaBoost")),
        "spotlight" => pill("paid", "lightning", tier_name("SuperBoost")),
        "boosted" => pill("paid", "lightning", tier_name("Boost")),
        _ => pill("", "seal-check", t("Hand-picked").into_owned()),
    };
    let kind = if item.bot {
        super::pages::ad_label::AdKind::Bots
    } else {
        super::pages::ad_label::AdKind::Servers
    };
    Some(
        hrow()
            .flex_wrap()
            .items_center()
            .gap(px(4.))
            .child(pill)
            .when(mark != "picked", |d| {
                d.child(super::pages::ad_label::ad_label(
                    SharedString::from(format!("ad-{}", item.id)),
                    kind,
                    item.name.clone(),
                ))
            })
            .into_any_element(),
    )
}

/// `BotLabel` (verified: a check inside; official: "Official bot").
pub fn bot_label(verified: bool, official: bool) -> AnyElement {
    // (lane badges) the shared BotLabel (profile/marks.rs)
    crate::ui::profile::bot_label(official, verified, "discover")
}

/// What a card needs from the page.
pub struct CardInput {
    pub banner: Option<String>,
    pub icon: Option<String>,
    pub action: Option<AnyElement>,
    pub on_open: Rc<dyn Fn(&mut Window, &mut App)>,
    /// Another picture in place of the drawn one (a team's banner)
    pub art: Option<AnyElement>,
    /// Another icon in place of the avatar (a team's logo or monogram)
    pub icon_el: Option<AnyElement>,
    /// After the name (a team's tag)
    pub after_name: Option<AnyElement>,
    /// Labels under the name, before the description (region, language)
    pub meta: Option<AnyElement>,
    /// Labels on the picture, top end (a team's Recruiting and Featured)
    pub marks: Vec<AnyElement>,
    /// Highlighted, as a featured listing
    pub highlight: bool,
    /// `--card-h` when the wall sets its own (teams: 0)
    pub min_h: Option<f32>,
}

impl CardInput {
    pub fn new(on_open: Rc<dyn Fn(&mut Window, &mut App)>) -> Self {
        Self {
            banner: None,
            icon: None,
            action: None,
            on_open,
            art: None,
            icon_el: None,
            after_name: None,
            meta: None,
            marks: Vec::new(),
            highlight: false,
            min_h: None,
        }
    }
}

/// `ListingCard`: the banner (or the listing's portrait in birds) with the
/// icon over its edge, the name with its mark, what it is about (three
/// lines), at most five tags, and the count with the action.
pub fn listing_card(item: &Listing, input: CardInput, window: &Window, cx: &App) -> AnyElement {
    let tk = crate::ui::frame::tok::current();
    let rtl = super::is_rtl();
    let p = super::colors(cx);
    let group = SharedString::from(format!("listing-{}", item.id));
    let hover_ring = dz::glass_hover();

    // (lane detailA) the band takes the card's top corners: GPUI clips square
    let top = tk.shape_card() - 1.;
    let mut banner = div().relative().h(px(100.)).flex_none().overflow_hidden().rounded_t(px(top));
    let drawn = {
        let (bot, category, id, count, online) =
            (item.bot, item.category.clone(), item.id.clone(), item.count, item.online);
        move || {
            super::discover_art::listing_art(bot, category.as_deref(), &id, count, online, top, 0.)
                .into_any_element()
        }
    };
    // decoded at the band's size, not the upload's (up to 1920 px, often
    // animated: ~8 MB a frame at full size; Discover went past 1 GB)
    let scale = window.scale_factor();
    // ... and at the width a card has in this window: always at 560 points an
    // animated banner of 200 frames took ~130 MB on a 274 point card (27.0.1)
    let wide = (f32::from(window.viewport_size().width) / f32::from(super::discover::columns_for(window))).clamp(256., 560.);
    let banner_url = input.banner.map(|url| crate::image_cache::fit(&url, wide, 100., scale));
    banner = match (input.art, banner_url) {
        (Some(art), url) => banner.child(art).when_some(url, |d, url| {
            d.child(img(url).absolute().inset_0().size_full().rounded_t(px(top)).object_fit(ObjectFit::Cover))
        }),
        // the uploaded banner alone, the drawn art only if it fails: with the
        // sky under it, its anti-aliased corners showed a coloured fringe
        (None, Some(url)) => banner.bg(dz::page()).child(
            img(url)
                .absolute()
                .inset_0()
                .size_full()
                .rounded_t(px(top))
                .object_fit(ObjectFit::Cover)
                .with_fallback(drawn),
        ),
        (None, None) => banner.bg(super::discover_art::sky(&item.id)).child(drawn()),
    };
    // `MarkSlot`: the paid mark, then the caller's labels, at the top end
    let mut slot: Vec<AnyElement> = Vec::new();
    if is_paid(item)
        && let Some(mark) = mark_pill(item)
    {
        slot.push(mark);
    }
    slot.extend(input.marks);
    if !slot.is_empty() {
        banner = banner.child(
            div()
                .absolute()
                .top(px(8.))
                .when(!rtl, |d| d.right(px(8.)))
                .when(rtl, |d| d.left(px(8.)))
                .flex()
                .flex_wrap()
                .when(!rtl, |d| d.justify_end())
                .when(rtl, |d| d.flex_row_reverse().justify_end())
                .gap(px(4.))
                .children(slot),
        );
    }

    let ring = div()
        .absolute()
        .top(px(70.))
        .when(!rtl, |d| d.left(px(8.)))
        .when(rtl, |d| d.right(px(8.)))
        .p(px(4.))
        .rounded(if item.bot { px(999.) } else { super::frame::server_radius(52.) + px(4.) })
        .bg(tk.card_solid)
        .group_hover(group.clone(), move |d| d.bg(hover_ring))
        .child(match input.icon_el {
            Some(el) => el,
            None if item.bot => super::avatar::avatar(input.icon, 52., &p, None),
            None => super::frame::server_icon(input.icon, &item.name, 52.),
        });

    let about = plain_description(&item.description);
    let description = if about.is_empty() {
        kit::start(
            div()
                .text_color(tk.fg_muted)
                .child(t("No description yet.").into_owned()),
        )
    } else {
        kit::auto_dir(&about).text_color(tk.fg_secondary)
    }
    .flex_none()
    .text_size(px(13.))
    .line_height(px(20.))
    .text_ellipsis().line_clamp(3);

    let mut tags = div()
        .flex()
        .flex_wrap()
        .when(rtl, |d| d.flex_row_reverse())
        .gap(px(4.))
        .mt_auto()
        .pt(px(4.))
        .max_h(px(56.))
        .overflow_hidden();
    for tag in item.tags.iter().take(5) {
        // (qa27) `<bdi>#{tag}</bdi>`: the tag's own letters decide where the
        // "#" goes ("#design" in Arabic too, "#ألعاب" with it on the right)
        let tag_rtl = zrzur_bidi::first_strong_direction(tag).is_some_and(|d| d.is_rtl());
        tags = tags.child(
            gpui_component::h_flex() // ltr-ok: the tag's own direction, as the web's <bdi>
                .when(tag_rtl, |d| d.flex_row_reverse())
                .flex_none()
                .h(px(24.))
                .px(px(8.))
                .items_center()
                .rounded(px(tk.shape_chip()))
                .bg(dz::glass_hover())
                .text_size(px(12.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(tk.fg_secondary)
                .whitespace_nowrap()
                .child(
                    div()
                        .font_weight(FontWeight::BOLD)
                        .text_color(dz::mark())
                        .child("#"),
                )
                .child(crate::ui::dir_text::auto_line(tag.clone())),
        );
    }

    let count = if item.bot {
        super::tf(
            "{0, plural, =0 {Not in any servers yet} one {In # server} other {In # servers}}",
            &[kit::n(item.count)],
        )
    } else {
        super::tf(
            "{0, plural, one {# member} other {# members}}",
            &[kit::n(item.count)],
        )
    };
    let has_tags = !item.tags.is_empty();
    let footer = hrow()
        .items_center()
        .justify_between()
        .gap(px(8.))
        .when(!has_tags, |d| d.mt_auto())
        .pt(px(8.))
        .child(
            hrow()
                .flex_1()
                .min_w_0()
                .min_h(px(48.))
                .gap(px(6.))
                .items_center()
                .text_size(px(12.))
                .line_height(px(16.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(tk.fg_secondary)
                .child(icon(
                    if item.bot { "robot" } else { "users" },
                    16.,
                    dz::mark(),
                ))
                .child(kit::start(
                    div().min_w_0().child(crate::ui::dir_text::says(count)),
                )),
        )
        .children(input.action.map(|a| div().flex_none().child(a)));

    let name = hrow()
        .min_w_0()
        .gap(px(6.))
        .items_center()
        .text_size(px(15.))
        .line_height(px(24.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(div().child(crate::ui::dir_text::name_one(&item.name)).min_w_0().truncate())
        .when_some(listing_badge(item), |d, id| {
            d.children(crate::ui::profile::badges::mark_hover(
                id,
                16.,
                &format!("discover-{}", item.id),
            ))
        })
        .when(item.bot, |d| {
            d.child(bot_label(item.verified, item.official))
        })
        .children(input.after_name);

    let body = v_flex()
        .flex_1()
        .min_w_0()
        .gap(px(4.))
        .pt(px(38.))
        .px(px(12.))
        .pb(px(12.))
        .child(name)
        .children(input.meta)
        .child(description)
        .when(has_tags, |d| d.child(tags))
        .child(footer);

    let open = input.on_open.clone();
    let hover_bg = dz::glass_hover();
    let border_strong = tk.border_strong;
    v_flex()
        .id(SharedString::from(format!("discover-card-{}", item.id)))
        .group(group)
        .flex_1()
        .relative()
        .min_w_0()
        .min_h(px(input.min_h.unwrap_or_else(|| card_h(window))))
        .overflow_hidden()
        .rounded(px(tk.shape_card()))
        .border_1()
        .border_color(if input.highlight {
            tk.accent.opacity(0.55)
        } else {
            dz::card_border()
        })
        .bg(dz::card_bg())
        .shadow(if input.highlight {
            let mut lift = kit::card_lift();
            lift.insert(
                0,
                gpui::BoxShadow {
                    color: tk.accent.opacity(0.25),
                    offset: gpui::point(px(0.), px(0.)),
                    blur_radius: px(0.),
                    spread_radius: px(1.),
                    inset: false,
                },
            );
            lift
        } else {
            kit::card_lift()
        })
        .text_color(tk.fg_primary)
        .cursor_pointer()
        .hover(move |d| d.bg(hover_bg).border_color(border_strong))
        .active(move |d| d.bg(hover_bg))
        .on_click(move |_, window, cx| open(window, cx))
        .child(banner)
        .child(ring)
        .child(body)
        .into_any_element()
}

/// `PromoteSlot`: a free top-row place, an invitation with a dashed edge.
pub fn promote_slot(
    bot: bool,
    name: String,
    window: &Window,
    on: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    let tk = crate::ui::frame::tok::current();
    v_flex()
        .id("discover-promote-slot")
        .min_w_0()
        .min_h(px(card_h(window)))
        .flex_1()
        .p(px(24.))
        .gap(px(8.))
        .when(!super::is_rtl(), |d| d.items_start())
        .when(super::is_rtl(), |d| d.items_end())
        .rounded(px(tk.shape_card()))
        .border_1()
        .border_dashed()
        .border_color(tk.accent.opacity(0.55))
        .bg(dz::glass_fill())
        .child(div().mb(px(8.)).child(icon("megaphone", 24., dz::mark())))
        .child(
            kit::start(div().text_size(px(16.)).font_weight(FontWeight::BOLD).text_color(tk.fg_primary))
                .child(if bot { t("Your bot here") } else { t("Your server here") }.into_owned()),
        )
        .child(
            kit::start(div().w_full().text_size(px(13.)).line_height(px(20.)).text_color(tk.fg_secondary)).child(crate::ui::dir_text::says(
                if bot {
                    t("Promoted bots show up first for everyone who looks for bots on Discover. Get added to more servers.")
                } else {
                    t("Promoted servers show up first for everyone who opens Discover. Get seen and grow faster.")
                }
                .into_owned(),
            )),
        )
        .child(
            hrow()
                .id("discover-promote")
                .mt_auto()
                .max_w_full()
                .h(px(if phone(window) { 44. } else { 40. }))
                .px(px(16.))
                .items_center()
                .rounded(px(tk.shape_button()))
                .map(crate::ui::kit::button::filled_look)
                .cursor_pointer()
                .text_size(px(14.))
                .font_weight(FontWeight::MEDIUM)
                .on_click(move |_, window, cx| on(window, cx))
                .child(div().min_w_0().truncate().child(crate::ui::dir_text::says_line(super::tf("Promote {0}", &[kit::s(name)])))),
        )
        .into_any_element()
}

/// `Owners::before`: the flock in the brand colour, dots on a 12 px grid
/// (1.25 px, soft to 1.75) that thin out towards the words; 75%.
pub fn owners_dots() -> impl IntoElement {
    let accent = crate::ui::frame::tok::current().accent;
    let rtl = super::is_rtl();
    gpui::canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            let (w, h) = (f32::from(b.size.width), f32::from(b.size.height));
            if w <= 0. {
                return;
            }
            let mut y = 6.;
            while y < h {
                let mut x = 6.;
                while x < w {
                    // linear-gradient(to left, black, transparent 72%):
                    // full at the end, none 72% of the way to the start
                    let from_end = if rtl { x / w } else { (w - x) / w };
                    let a = (1. - from_end / 0.72).clamp(0., 1.) * 0.75;
                    if a > 0. {
                        let r = 1.5;
                        window.paint_quad(
                            gpui::fill(
                                gpui::Bounds::new(
                                    gpui::point(b.origin.x + px(x - r), b.origin.y + px(y - r)),
                                    gpui::size(px(r * 2.), px(r * 2.)),
                                ),
                                accent.opacity(a),
                            )
                            .corner_radii(gpui::Corners::all(px(r))),
                        );
                    }
                    x += 12.;
                }
                y += 12.;
            }
        },
    )
    .absolute()
    .inset_0()
}

/// `Hero`: the sky of birds edge to edge, the title on its lower part.
/// `width` is the scroll box's (the web's `cqw`); `lit` birds wear the
/// online colour.
pub fn hero(lit: usize, title: String, line: String, width: f32) -> AnyElement {
    let rtl = super::is_rtl();
    let tk = crate::ui::frame::tok::current();
    let narrow = width < 600.;
    let height = if narrow { 280. } else { 340. };
    let inset = (width / 2. - 560.).max(16.);
    let size = (width * 0.038).clamp(30., 48.);
    let picture = super::pages::designs::flock_stage::sky_picture(lit, rtl);
    div()
        .relative()
        .w_full()
        .h(px(height))
        .overflow_hidden()
        .bg(dz::page())
        .child(
            img(picture)
                .absolute()
                .inset_0()
                .size_full()
                .object_fit(ObjectFit::Cover),
        )
        .child(
            v_flex()
                .absolute()
                .bottom(px(24.))
                .left(px(inset))
                .right(px(inset))
                .gap(px(8.))
                .when(rtl, |d| d.items_end())
                .child(
                    kit::start(div())
                        .max_w(px(760.))
                        .text_size(px(size))
                        .line_height(px(size * if rtl { 1.25 } else { 1.15 }))
                        .font_weight(FontWeight::BOLD)
                        .text_color(tk.fg_primary)
                        .child(crate::ui::dir_text::says(title)),
                )
                .child(
                    kit::start(div())
                        .max_w(px(48. * 8.2))
                        .text_size(px(15.))
                        .line_height(px(24.))
                        .text_color(tk.fg_secondary)
                        .child(crate::ui::dir_text::says(line)),
                ),
        )
        .into_any_element()
}

// ------------------------------------------------------------------ find.ts

/// `normalise`: lower case, no vowel marks, any alef, ya or ta marbuta.
pub fn normalise(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.to_lowercase().chars() {
        match c {
            '\u{0300}'..='\u{036F}' | '\u{064B}'..='\u{065F}' | '\u{0670}' | '\u{0640}' => {}
            'آ' | 'أ' | 'إ' => out.push('ا'),
            'ى' => out.push('ي'),
            'ة' => out.push('ه'),
            c => match fold(c) {
                Some(base) => out.push_str(base),
                None => out.push(c),
            },
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `normalize("NFKD")` without its marks, for the letters people type:
/// a Latin letter with an accent is the letter alone.
fn fold(c: char) -> Option<&'static str> {
    const TABLE: &[(&str, &str)] = &[
        ("àáâãäåāăą", "a"),
        ("çćĉċč", "c"),
        ("ďđ", "d"),
        ("èéêëēĕėęě", "e"),
        ("ĝğġģ", "g"),
        ("ĥħ", "h"),
        ("ìíîïĩīĭįı", "i"),
        ("ĵ", "j"),
        ("ķ", "k"),
        ("ĺļľŀł", "l"),
        ("ñńņňŉ", "n"),
        ("òóôõöøōŏő", "o"),
        ("ŕŗř", "r"),
        ("śŝşšș", "s"),
        ("ţťŧț", "t"),
        ("ùúûüũūŭůűų", "u"),
        ("ŵ", "w"),
        ("ýÿŷ", "y"),
        ("źżž", "z"),
        ("ß", "ss"),
        ("æ", "ae"),
        ("œ", "oe"),
        ("ﬁ", "fi"),
        ("ﬂ", "fl"),
        ("ё", "е"),
        ("й", "и"),
    ];
    TABLE.iter().find(|(set, _)| set.contains(c)).map(|(_, base)| *base)
}

/// `score`: every word typed is found somewhere; the name counts most.
pub fn score(item: &Listing, query: &str) -> u32 {
    let q = normalise(query);
    let q = q.strip_prefix('#').unwrap_or(&q);
    let words: Vec<&str> = q.split(' ').filter(|w| !w.is_empty()).collect();
    if words.is_empty() {
        return 0;
    }
    let name = normalise(&item.name);
    let tags: Vec<String> = item.tags.iter().map(|t| normalise(t)).collect();
    let about = normalise(&item.description);
    let mut total = 0;
    for word in words {
        if name.starts_with(word) {
            total += 8;
        } else if name.contains(word) {
            total += 5;
        } else if tags.iter().any(|t| t.starts_with(word)) {
            total += 4;
        } else if about.contains(word) {
            total += 1;
        } else {
            return 0;
        }
    }
    total
}

/// `findLocal`: the items that match, best first, each one once.
pub fn find_local(items: &[Listing], query: &str) -> Vec<Listing> {
    let mut best: Vec<(Listing, u32)> = Vec::new();
    for item in items {
        let points = score(item, query);
        if points > 0 && !best.iter().any(|(i, _)| i.id == item.id) {
            best.push((item.clone(), points));
        }
    }
    best.sort_by(|a, b| b.1.cmp(&a.1));
    best.into_iter().map(|(i, _)| i).collect()
}

/// `mergeResults`: the API's order first, then what only this page knew.
pub fn merge_results(answered: &[Listing], local: &[Listing]) -> Vec<Listing> {
    let mut out = answered.to_vec();
    out.extend(
        local
            .iter()
            .filter(|l| !answered.iter().any(|a| a.id == l.id))
            .cloned(),
    );
    out
}

// ------------------------------------------------------------- plainText.ts

/// `plainDescription`: a description as plain words (marks taken away, a
/// hidden part kept hidden), one line.
pub fn plain_description(source: &str) -> String {
    let mut lines = Vec::new();
    for line in source.lines() {
        let trimmed = line.trim_start();
        // code fences: keep the code, drop the fence lines
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            continue;
        }
        let mut l = trimmed;
        // headings, quotes, list marks
        let hashes = l.chars().take_while(|c| *c == '#').count();
        if (1..=6).contains(&hashes) && l[hashes..].starts_with([' ', '\t']) {
            l = l[hashes..].trim_start();
        }
        if let Some(rest) = l.strip_prefix('>') {
            l = rest.strip_prefix(' ').unwrap_or(rest);
        }
        for mark in ["- ", "* ", "+ "] {
            if let Some(rest) = l.strip_prefix(mark) {
                l = rest.trim_start();
            }
        }
        let digits = l.chars().take_while(|c| c.is_ascii_digit()).count();
        if digits > 0
            && l[digits..].starts_with([')', '.'])
            && l[digits + 1..].starts_with([' ', '\t'])
        {
            l = l[digits + 1..].trim_start();
        }
        for check in ["[ ] ", "[x] ", "[X] "] {
            if let Some(rest) = l.strip_prefix(check) {
                l = rest;
            }
        }
        // rules on a line of their own
        let rule: String = l.chars().filter(|c| !c.is_whitespace()).collect();
        if rule.len() >= 3
            && (rule.chars().all(|c| c == '-')
                || rule.chars().all(|c| c == '*')
                || rule.chars().all(|c| c == '_'))
        {
            continue;
        }
        lines.push(l.to_owned());
    }
    let mut text = lines.join(" ");
    // hidden parts stay hidden
    while let Some(start) = text.find("||") {
        match text[start + 2..].find("||") {
            Some(end) if end > 0 => text.replace_range(start..start + 2 + end + 2, "…"),
            _ => break,
        }
    }
    // pictures and links: their words
    let mut out = String::with_capacity(text.len());
    let mut rest = text.as_str();
    while let Some(open) = rest.find('[') {
        let bang = open > 0 && rest[..open].ends_with('!');
        let close = rest[open..].find("](").map(|c| open + c);
        let end = close.and_then(|c| rest[c..].find(')').map(|e| c + e));
        match (close, end) {
            (Some(c), Some(e))
                if !rest[c + 2..e].contains(' ') || rest[c + 2..e].contains(" \"") =>
            {
                out.push_str(&rest[..if bang { open - 1 } else { open }]);
                out.push_str(&rest[open + 1..c]);
                rest = &rest[e + 1..];
            }
            _ => {
                out.push_str(&rest[..=open]);
                rest = &rest[open + 1..];
            }
        }
    }
    out.push_str(rest);
    // <https://…> and emphasis marks
    let out = out
        .replace("<https://", "https://")
        .replace("<http://", "http://")
        .replace("<mailto:", "mailto:");
    let mut words = String::with_capacity(out.len());
    let chars: Vec<char> = out.chars().collect();
    for (i, c) in chars.iter().enumerate() {
        match c {
            '*' | '`' => continue,
            '~' if chars.get(i + 1) == Some(&'~') || (i > 0 && chars[i - 1] == '~') => continue,
            '_' => {
                // underscores only around whole words
                let before = i == 0 || !chars[i - 1].is_alphanumeric();
                let after = i + 1 >= chars.len() || !chars[i + 1].is_alphanumeric();
                if before || after {
                    continue;
                }
                words.push('_');
            }
            '>' if i > 0 && chars[i - 1].is_ascii_alphanumeric() && words.contains("://") => {}
            c => words.push(*c),
        }
    }
    words.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listing(name: &str, tags: &[&str], about: &str) -> Listing {
        Listing::from(
            &serde_json::json!({"_id": name, "name": name, "description": about, "tags": tags, "member_count": 1}),
            false,
        )
        .unwrap()
    }

    #[test]
    fn finds_like_the_web() {
        let items = vec![
            listing("Chess club", &["games"], "We play"),
            listing("Arab games", &[], "ألعاب"),
        ];
        assert_eq!(find_local(&items, "chess").len(), 1);
        assert_eq!(find_local(&items, "games")[0].id, "Arab games");
        assert!(score(&items[1], "العاب") > 0);
        assert_eq!(normalise("Café  Über"), "cafe uber");
    }

    #[test]
    fn plain_words() {
        assert_eq!(
            plain_description("# Hi **there**\n- [site](https://x.y) ||secret||"),
            "Hi there site …"
        );
    }
}

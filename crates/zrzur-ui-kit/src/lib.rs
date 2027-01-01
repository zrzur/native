//! The design kit: the web's shared parts (`packages/client/components/ui`),
//! ported one to one so every native screen draws them the same way and
//! looks exactly like the web. One file per web part:
//!
//! | web (`components/ui/…`)                         | here                                   |
//! |-------------------------------------------------|----------------------------------------|
//! | themes/zrzurTheme.ts, themeLibrary.ts, …        | `crate::theme::{tokens, library, saved}`, [`tokens`], [`set_theme`] |
//! | components/design/Text.tsx                      | [`text`]                               |
//! | icons/Icon.tsx, drawings.ts, BotIcon, RulesIcon, FeatherIcon, DrawnFeather, PremiumArt | [`icon`] |
//! | components/design/Button.tsx                    | [`button`]                             |
//! | components/design/IconButton.tsx                | [`icon_button`]                        |
//! | components/design/Ripple.tsx                    | [`ripple`] (press feedback)            |
//! | components/design/TextField.tsx                 | [`text_field`]                         |
//! | components/design/Checkbox.tsx                  | [`checkbox`]                           |
//! | components/design/Toggle.tsx, Switch.tsx        | [`toggle`]                             |
//! | components/design/Radio.tsx                     | [`radio`]                              |
//! | components/design/Slider.tsx                    | [`slider`]                             |
//! | components/design/Segmented.tsx                 | [`segmented`]                          |
//! | components/design/LineTabs.tsx                  | [`line_tabs`]                          |
//! | components/design/ChoiceCards.tsx               | [`choice_cards`]                       |
//! | components/design/Badge.tsx, Unreads.tsx, UserStatus.tsx | [`badge`]                     |
//! | components/design/Avatar.tsx, themes/Masks.tsx  | [`avatar`]                             |
//! | components/floating/Tooltip.tsx                 | [`tooltip`]                            |
//! | components/design/Menu.tsx, MenuButton.tsx      | [`menu`]                               |
//! | components/design/FloatingSelect.tsx            | [`select`]                             |
//! | components/design/List.tsx                      | [`list`]                               |
//! | components/design/CategoryButton.tsx            | [`category_button`]                    |
//! | components/design/EmptyState.tsx                | [`empty_state`]                        |
//! | components/design/Fab.tsx                       | [`fab`]                                |
//! | components/design/LoadingProgress.tsx           | [`progress`]                           |
//! | components/design/Snackbar.tsx                  | [`snackbar`]                           |
//! | components/design/ColourWell.tsx                | [`colour_well`]                        |
//! | components/design/Dialog.tsx                    | `dialog` in the app (re-exports `ui::modals::frame`) |
//! | (the box surface of styles.css, popovers)       | [`surface`]                            |
//! | components/layout/{Column,Row,Main,Header}.tsx  | [`layout`]                             |
//! | components/navigation/*                         | [`navigation`]                         |
//! | motion/presets.ts, micro.ts, engine.ts          | [`motion`]                             |
//! | motion/MotionPresence.tsx, CSS transitions/loops | [`presence`]                          |
//! | countryFlags.ts, emojis.ts                      | [`emojis`]                             |
//! | (all of it, in every state)                     | `gallery` in the app (dev command `kit`) |
//!
//! Colours come from [`tokens`] (the theme in effect); right-to-left
//! mirrors through [`hrow`] and [`rtl`].

use std::sync::{Arc, OnceLock};

use gpui::{
    App, FontWeight, Hsla, ParentElement, SharedString, Styled, div, prelude::FluentBuilder, px,
};
use gpui_component::h_flex;

use crate::theme::{ThemeSettings, Tokens};
// `crate::theme::…` as in the app (crates/zrzur-design)
use zrzur_design as theme;

// (K38 split) the parts below came from the app with the kit
pub mod bidi_text;
pub mod dir_text;
pub mod emoji_data;
pub mod host;
pub mod image_cache;
pub mod rolling;
pub mod selection;
pub mod tok;

/// `color-mix`, alpha mixed too (the frame's `mix`).
pub use zrzur_design::tokens::mix_straight as mix;

/// The palette as a global, so every view reads the same colours.
pub struct Colors(pub zrzur_design::Palette);
impl gpui::Global for Colors {}

pub fn colors(cx: &App) -> zrzur_design::Palette {
    cx.global::<Colors>().0
}

/// A message with positional `{0}`, `{1}` … arguments.
pub fn tf(key: &str, args: &[zrzur_i18n::Arg<'_>]) -> String {
    const NAMES: [&str; 6] = ["0", "1", "2", "3", "4", "5"];
    let named: Vec<(&str, zrzur_i18n::Arg<'_>)> = args
        .iter()
        .cloned()
        .enumerate()
        .map(|(i, a)| (NAMES[i.min(5)], a))
        .collect();
    zrzur_i18n::t_args(key, &named)
}

/// A text argument for [`tf`] / `t_args`.
pub fn arg(value: impl Into<String>) -> zrzur_i18n::Arg<'static> {
    zrzur_i18n::Arg::Str(std::borrow::Cow::Owned(value.into()))
}

/// Whether the interface language reads right to left.
pub fn is_rtl() -> bool {
    zrzur_i18n::locale().is_rtl()
}

pub mod alive; // (lane fixJ) press, lift, spin, wiggle and chevrons of buttons
pub mod avatar;
pub mod badge;
pub mod button;
pub mod category_button;
pub mod checkbox;
pub mod choice_cards;
pub mod colour_well;
mod drawings;
pub mod emojis;
pub mod empty_state;
pub mod fab;
pub mod focus;
pub mod icon;
pub mod icon_button;
pub mod layout;
pub mod line_tabs;
pub mod list;
pub mod menu;
pub mod motion;
pub mod navigation;
pub mod pop; // (lane motion) live pops (reaction chips)
pub mod presence;
pub mod progress;
pub mod radio;
pub mod ripple;
pub mod search_grow; // (lane buttons) the search field that grows on focus
pub mod segmented;
pub mod select;
pub mod skeleton;
pub mod slider;
pub mod snackbar;
pub mod surface;
pub mod text;
pub mod text_field;
pub mod toggle;
pub mod tooltip;
pub mod type_scale;

pub use avatar::{Avatar, AvatarShape, Holepunch};
pub use badge::{Badge, BadgeSize, Presence, Unreads, UserStatus, user_status};
pub use button::{Button, ButtonGroup, ButtonSize, ButtonVariant};
pub use category_button::{CategoryAction, CategoryButton, CategoryVariant, category_group};
pub use checkbox::Checkbox;
pub use choice_cards::{Choice, ChoiceCards};
pub use colour_well::ColourWell;
pub use empty_state::{EmptyArt, EmptyState};
pub use fab::Fab;
pub use icon::{bot_icon, drawn_feather, feather_icon, filled_icon, icon, rules_icon};
pub use icon_button::{
    IconButton, IconButtonShape, IconButtonSize, IconButtonVariant, IconButtonWidth,
};
pub use layout::{Gap, column, header, main, row};
pub use line_tabs::LineTabs;
pub use list::{ListItem, list, list_subheader};
pub use menu::{MenuButton, MenuButtonAttention, MenuButtonSize, MenuItem, menu_surface};
pub use progress::{circular_progress, spinner};
pub use radio::{Radio, RadioOption};
pub use segmented::Segmented;
pub use select::{Select, SelectOption};
pub use slider::Slider;
pub use snackbar::{SnackbarItem, Snackbars};
pub use surface::{panel, popover};
pub use text::{Typo, text};
pub use text_field::TextField;
pub use toggle::{OverrideState, OverrideSwitch, Toggle};
pub use tooltip::{tooltip, tooltip_box};

// ------------------------------------------------------------ theme

/// The theme in effect: the Appearance settings and their tokens.
pub struct KitTheme {
    pub settings: ThemeSettings,
    pub tokens: Arc<Tokens>,
}
impl gpui::Global for KitTheme {}

fn default_tokens() -> Arc<Tokens> {
    static DEFAULT: OnceLock<Arc<Tokens>> = OnceLock::new();
    DEFAULT.get_or_init(|| Arc::new(Tokens::default())).clone()
}

/// The `--z-*` tokens of the theme in effect (Midnight Pulse until
/// [`set_theme`] is called).
pub fn tokens(cx: &App) -> Arc<Tokens> {
    cx.try_global::<KitTheme>()
        .map(|k| k.tokens.clone())
        .unwrap_or_else(default_tokens)
}

/// The Appearance settings in effect.
pub fn theme_settings(cx: &App) -> ThemeSettings {
    cx.try_global::<KitTheme>()
        .map(|k| k.settings.clone())
        .unwrap_or_default()
}

/// Switch the whole app to a theme (preset, accent, mode, surfaces,
/// radius, density): the kit's tokens and the palette every view reads
/// (`crate::ui::colors`) follow, and every window redraws.
pub fn set_theme(settings: ThemeSettings, cx: &mut App) {
    let tokens = Arc::new(Tokens::compute(&settings));
    cx.set_global(crate::Colors(tokens.palette()));
    // the frame tokens (`ui::frame::tok`) read without a cx (review item 5)
    crate::tok::set(tokens.clone());
    cx.set_global(KitTheme { settings, tokens });
    cx.refresh_windows();
}

// ------------------------------------------------------------ helpers

/// Whether the interface reads right to left (Arabic).
pub fn rtl() -> bool {
    crate::is_rtl()
}

/// A row that mirrors in right-to-left (`display: flex` in a `dir=rtl` page).
pub fn hrow() -> gpui::Div {
    h_flex().when(rtl(), |d| d.flex_row_reverse())
}

/// `justify-content: flex-end` (and [`justify_row_start`]): the children
/// packed at the row's own end, which is the left of an [`hrow`] in
/// right-to-left. GPUI's `justify_end()` / `justify_start()` are `end` /
/// `start`: physical sides that do not turn with a reversed row (Maher
/// 2026-12-18: the Arabic settings list sat on the far right edge, away
/// from its page, on a wide window).
pub fn justify_row_end<D: gpui::Styled>(mut d: D) -> D {
    d.style().justify_content = Some(gpui::JustifyContent::FlexEnd);
    d
}

/// `justify-content: flex-start`: packed at the row's own start (the right
/// of an [`hrow`] in right-to-left).
pub fn justify_row_start<D: gpui::Styled>(mut d: D) -> D {
    d.style().justify_content = Some(gpui::JustifyContent::FlexStart);
    d
}

/// Text aligned to the reading start (`text-align: start`).
pub fn start(d: gpui::Div) -> gpui::Div {
    if rtl() { d.text_right() } else { d }
}

/// A run of text with the web's size, line height, weight and colour.
pub fn run(
    s: impl Into<SharedString>,
    size: f32,
    line: f32,
    weight: FontWeight,
    color: Hsla,
) -> gpui::Div {
    div()
        .text_size(px(size))
        .line_height(px(line))
        .font_weight(weight)
        .text_color(color)
        .child(s.into())
}

/// The corner sizes of the corner setting in effect (`--z-shape-*`,
/// zrzurTheme.ts; review item 15), for code without a `cx`: card and dialog
/// radius + 6, menu radius + 2, row radius - 2, field and button the radius,
/// chip 8. At the default radius 10: 16, 16, 12, 8, 10, 10, 8.
pub mod shape {
    fn t() -> std::sync::Arc<crate::theme::Tokens> {
        crate::tok::current()
    }
    pub fn card() -> f32 {
        t().shape_card()
    }
    pub fn dialog() -> f32 {
        t().shape_dialog()
    }
    pub fn menu() -> f32 {
        t().shape_menu()
    }
    pub fn row() -> f32 {
        t().shape_row()
    }
    pub fn field() -> f32 {
        t().shape_field()
    }
    pub fn button() -> f32 {
        t().shape_button()
    }
    pub fn inner() -> f32 {
        t().shape_inner()
    }
    pub fn chip() -> f32 {
        t().shape_chip()
    }

    // (lane detailA) the web's static radius scale (stoatWebTheme
    // `--borderRadius-*`), for the places the web writes one of these
    pub const XS: f32 = 4.;
    pub const SM: f32 = 8.;
    pub const MD: f32 = 10.;
    pub const LG: f32 = 12.;
    pub const LI: f32 = 16.;
    pub const XL: f32 = 20.;
    pub const XLI: f32 = 24.;
    pub const XXL: f32 = 32.;

    /// `Avatar shape="rounded-square"`: radius 10 in the 32-unit box, so it
    /// scales with the size (48 -> 15, 20 -> 6.25).
    pub fn rounded_square(size: f32) -> f32 {
        size * 10. / 32.
    }

    /// The radius of a part that sits `inset` px inside a parent of radius
    /// `outer` (a border, a padding): `outer - inset`, never below 0.
    pub fn inner_of(outer: f32, inset: f32) -> f32 {
        (outer - inset).max(0.)
    }

    /// GPUI clips children to a rectangle, never to the parent's rounded
    /// corners: a strip or band that touches the parent's edge takes the
    /// parent's corners on that edge itself. Start/end follow the reading
    /// direction (Arabic: start is the right).
    pub fn edge_start<E: gpui::Styled>(e: E, r: f32) -> E {
        if super::rtl() {
            e.rounded_r(gpui::px(r))
        } else {
            e.rounded_l(gpui::px(r))
        }
    }
    pub fn edge_end<E: gpui::Styled>(e: E, r: f32) -> E {
        if super::rtl() {
            e.rounded_l(gpui::px(r))
        } else {
            e.rounded_r(gpui::px(r))
        }
    }
    pub fn edge_top<E: gpui::Styled>(e: E, r: f32) -> E {
        e.rounded_t(gpui::px(r))
    }
    pub fn edge_bottom<E: gpui::Styled>(e: E, r: f32) -> E {
        e.rounded_b(gpui::px(r))
    }

    /// A coloured stripe on a card's start edge (an embed's or a bot card's
    /// colour, a notice's tone): `width` wide to its very ends, its inner
    /// edge straight, cut only by the card's rounded corners. A narrow strip
    /// alone cannot do that: GPUI clamps a quad's radius to half its width
    /// (a 4 px strip gets 2 px). A start border can't either: it thins out
    /// along the corner and curves into the card. So a wide box with the
    /// card's radius `r` is painted, and a `width` wide window shows only its
    /// start (GPUI clips children to a rectangle, here just what is wanted).
    /// Add it as a child of a `relative()` card; `border`: the card's own
    /// border width, which the stripe covers (absolute children sit inside
    /// it); 0 keeps the border outside it. Takes no mouse; Arabic: right.
    pub fn start_stripe(width: f32, colour: gpui::Hsla, r: f32, border: f32) -> gpui::Div {
        start_stripe_dir(width, colour, r, border, super::rtl())
    }
    /// `start_stripe` for a card with its own direction (an embed written
    /// in Arabic in an English app): `rtl` puts the stripe on the right.
    pub fn start_stripe_dir(
        width: f32,
        colour: gpui::Hsla,
        r: f32,
        border: f32,
        rtl: bool,
    ) -> gpui::Div {
        use gpui::{ParentElement as _, Styled as _, div, px};
        // wide enough that its far corners stay out of the window
        let body = div()
            .absolute()
            .top_0()
            .bottom_0()
            .w(px(width + 2. * r))
            .rounded(px(r))
            .bg(colour);
        let window = div()
            .absolute()
            .top(px(-border))
            .bottom(px(-border))
            .w(px(width))
            .overflow_hidden();
        if rtl {
            window.right(px(-border)).child(body.right_0())
        } else {
            window.left(px(-border)).child(body.left_0())
        }
    }

    /// (lane detailA) A panel's rounded top-start corner that its children
    /// cannot paint square: GPUI clips children to a rectangle, so a
    /// header's fill showed a small square corner over the panel's curve.
    /// Two overlays, drawn after the children of a `relative()` +
    /// `overflow_hidden()` panel: a mask (a box `BLEED` bigger on every
    /// side whose border, in the colour behind the panel, has an inner
    /// radius of `r` at the corner) and the panel's hairline (top and
    /// start edges, same radius). Neither takes the mouse. `border`: the
    /// panel's own border width (absolute children sit inside it).
    pub fn top_start_corner(
        r: f32,
        border: f32,
        behind: gpui::Hsla,
        line: gpui::Hsla,
        rtl: bool,
    ) -> [gpui::Div; 2] {
        use gpui::{Styled as _, div, px};
        const BLEED: f32 = 16.;
        let out = BLEED + border;
        let mask = div()
            .absolute()
            .top(px(-out))
            .left(px(-out))
            .right(px(-out))
            .bottom(px(-out))
            .border(px(BLEED))
            .border_color(behind);
        let mask = if rtl {
            mask.rounded_tr(px(r + BLEED))
        } else {
            mask.rounded_tl(px(r + BLEED))
        };
        let hair = div()
            .absolute()
            .top(px(-border))
            .left(px(-border))
            .right(px(-border))
            .bottom(px(-border))
            .border_t_1()
            .border_color(line);
        let hair = if rtl {
            hair.border_r_1().rounded_tr(px(r))
        } else {
            hair.border_l_1().rounded_tl(px(r))
        };
        [mask, hair]
    }
}

/// `font-variant-numeric: tabular-nums` (review item 10; the web sets it in
/// 61 places). Zrzur Sans's Latin digits are already one width (600 units)
/// and its fonts carry no `tnum` feature, so this asks for it the way CSS
/// does and changes nothing visible with the bundled fonts.
pub fn tabular<E: Styled>(e: E) -> E {
    e.font_features(gpui::FontFeatures(Arc::new(vec![("tnum".into(), 1)])))
}

/// CSS font-weight numbers the web uses (550, 650 …) to GPUI weights.
pub fn weight(w: u16) -> FontWeight {
    FontWeight(w as f32)
}

/// A child id under a part's id (`(id, index)`), for rows of a list.
pub fn sub(id: &gpui::ElementId, i: impl std::fmt::Display) -> gpui::ElementId {
    gpui::ElementId::from((id.clone(), SharedString::from(i.to_string())))
}

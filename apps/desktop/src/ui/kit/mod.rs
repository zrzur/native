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
//! | components/design/Dialog.tsx                    | [`dialog`] (re-exports `ui::modals::frame`) |
//! | (the box surface of styles.css, popovers)       | [`surface`]                            |
//! | components/layout/{Column,Row,Main,Header}.tsx  | [`layout`]                             |
//! | components/navigation/*                         | [`navigation`]                         |
//! | motion/presets.ts, micro.ts, engine.ts          | [`motion`]                             |
//! | motion/MotionPresence.tsx, CSS transitions/loops | [`presence`]                          |
//! | countryFlags.ts, emojis.ts                      | [`emojis`]                             |
//! | (all of it, in every state)                     | [`gallery`] (dev command `kit`)        |
//!
//! Colours come from [`tokens`] (the theme in effect); right-to-left
//! mirrors through [`hrow`] and [`rtl`].

use std::sync::{Arc, OnceLock};

use gpui::{
    App, FontWeight, Hsla, ParentElement, SharedString, Styled, div, prelude::FluentBuilder, px,
};
use gpui_component::h_flex;

use crate::theme::{ThemeSettings, Tokens};

pub mod avatar;
pub mod badge;
pub mod button;
pub mod category_button;
pub mod checkbox;
pub mod choice_cards;
pub mod colour_well;
pub mod dialog;
mod drawings;
pub mod emojis;
pub mod empty_state;
pub mod fab;
pub mod gallery;
pub mod icon;
pub mod icon_button;
pub mod layout;
pub mod line_tabs;
pub mod list;
pub mod menu;
pub mod motion;
pub mod presence;
pub mod skeleton;
pub mod navigation;
pub mod progress;
pub mod radio;
pub mod ripple;
pub mod segmented;
pub mod select;
pub mod slider;
pub mod snackbar;
pub mod surface;
pub mod text;
pub mod text_field;
pub mod toggle;
pub mod tooltip;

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
    cx.set_global(crate::ui::Colors(tokens.palette()));
    // the frame tokens (`ui::frame::tok`) read without a cx (review item 5)
    crate::ui::frame::tok::set(tokens.clone());
    cx.set_global(KitTheme { settings, tokens });
    cx.refresh_windows();
}

// ------------------------------------------------------------ helpers

/// Whether the interface reads right to left (Arabic).
pub fn rtl() -> bool {
    crate::ui::is_rtl()
}

/// A row that mirrors in right-to-left (`display: flex` in a `dir=rtl` page).
pub fn hrow() -> gpui::Div {
    h_flex().when(rtl(), |d| d.flex_row_reverse())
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

/// CSS font-weight numbers the web uses (550, 650 …) to GPUI weights.
pub fn weight(w: u16) -> FontWeight {
    FontWeight(w as f32)
}

/// A child id under a part's id (`(id, index)`), for rows of a list.
pub fn sub(id: &gpui::ElementId, i: impl std::fmt::Display) -> gpui::ElementId {
    gpui::ElementId::from((id.clone(), SharedString::from(i.to_string())))
}

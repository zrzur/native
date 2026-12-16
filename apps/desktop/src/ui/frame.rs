//! The window's frame, as the web draws it: the frame tokens (`--z-*` of
//! `components/ui/themes/zrzurTheme.ts`, dark "Midnight Pulse"), the web's
//! icons (Hugeicons, outline weight 1.5) and the title bar
//! (`components/app/interface/desktop/Titlebar.tsx` + `placeLabel.ts`).

use gpui::{
    AnyElement, App, Hsla, InteractiveElement, IntoElement, ParentElement, Rgba, SharedString,
    Styled, Svg, Window, WindowControlArea, div, img, prelude::FluentBuilder, px, rgb,
    svg,
};
use gpui_component::h_flex;
use zrzur_core::models as v0;
use zrzur_i18n::t;

use crate::state::{AppState, Route};

fn c(hex: u32) -> Hsla {
    Hsla::from(Rgba::from(rgb(hex)))
}

fn white(alpha: f32) -> Hsla {
    gpui::white().opacity(alpha)
}

/// The frame's colours, by their web token names. (lane kit, review item 5)
/// They follow the theme in effect: `crate::ui::kit::set_theme` hands its
/// tokens to [`tok::set`], so the 1800 `tok::*()` call sites switch with
/// light mode, presets and accents without a `cx`. Until a theme is set
/// they are Midnight Pulse (`Tokens::default()`), the values these
/// functions returned before.
pub mod tok {
    use super::*;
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
    pub fn bg_frame() -> Hsla { read(|t| t.bg_frame) }
    /// `--z-bg-sidebar` / `--z-bg-nav`
    pub fn bg_sidebar() -> Hsla { read(|t| t.bg_sidebar) }
    /// `--z-bg-raised`
    pub fn bg_raised() -> Hsla { read(|t| t.bg_raised) }
    /// `--z-bg-dock` (brand shell)
    pub fn bg_dock() -> Hsla { read(|t| t.bg_dock) }
    /// `--z-nav-hover`
    pub fn nav_hover() -> Hsla { read(|t| t.nav_hover) }
    /// `--z-nav-selected`
    pub fn nav_selected() -> Hsla { read(|t| t.nav_selected) }
    /// `--z-border-subtle`: rgb(255 255 255 / 0.06)
    pub fn border_subtle() -> Hsla { read(|t| t.border_subtle) }
    /// `--z-border-soft`
    pub fn border_soft() -> Hsla { read(|t| t.border_soft) }
    /// `--z-border-strong` (slate 2)
    pub fn border_strong() -> Hsla { read(|t| t.border_strong) }
    /// `--z-dock-border`: fg-primary 9%
    pub fn dock_border() -> Hsla { read(|t| t.fg_primary.opacity(0.09)) }
    pub fn fg_primary() -> Hsla { read(|t| t.fg_primary) }
    pub fn fg_secondary() -> Hsla { read(|t| t.fg_secondary) }
    pub fn fg_muted() -> Hsla { read(|t| t.fg_muted) }
    /// `--z-icon-muted` (= `--z-nav-icon`), as the browser resolves it
    pub fn icon_muted() -> Hsla { read(|t| t.icon_muted) }
    /// `--z-icon-neutral`
    pub fn icon_neutral() -> Hsla { read(|t| t.icon_neutral) }
    /// `--z-icon-accent` (lane icons): what icon.css mixes 18% of into
    /// `currentColor` for icons without a role colour
    pub fn icon_accent() -> Hsla { read(|t| t.icon_accent) }
    /// `--z-icon-hover`
    pub fn icon_hover() -> Hsla { read(|t| t.icon_hover) }
    /// `--z-icon-active` (accent text)
    pub fn icon_active() -> Hsla { read(|t| t.icon_active) }
    pub fn accent() -> Hsla { read(|t| t.accent) }
    /// `--z-accent-fill`: the filled buttons' colour
    pub fn accent_fill() -> Hsla { read(|t| t.accent_fill) }
    pub fn mention_badge() -> Hsla { read(|t| t.mention_badge) }
    /// `--z-unread` (header primary)
    pub fn unread() -> Hsla { read(|t| t.unread) }
    /// `--z-danger` (text and icons)
    pub fn danger() -> Hsla { read(|t| t.danger) }
    /// `--z-danger-strong` (fills)
    pub fn danger_strong() -> Hsla { read(|t| t.danger_strong) }
    pub fn presence_online() -> Hsla { read(|t| t.presence_online) }
    pub fn status_warning() -> Hsla { read(|t| t.status_warning) }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn close(a: Hsla, hex: u32, alpha: f32) {
            let a: gpui::Rgba = a.into();
            let b: gpui::Rgba = gpui::rgb(hex);
            let d = (a.r - b.r).abs() + (a.g - b.g).abs() + (a.b - b.b).abs();
            assert!(d < 0.03 && (a.a - alpha).abs() < 0.01, "{a:?} vs #{hex:06X}/{alpha}");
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
            let s = crate::theme::ThemeSettings { dark: false, ..Default::default() };
            set(Arc::new(Tokens::compute(&s)));
            assert!(fg_primary().l < 0.4, "light theme ink is dark");
            assert!(bg_sidebar().l > 0.6, "light theme sidebar is light");
            set(Arc::new(Tokens::default()));
        }
    }
}

pub use crate::theme::tokens::mix_straight as mix; // (lane infra) color-mix, alpha mixed too

/// One of the web's icons (`assets/frame/icons/<name>.svg`), `size` px,
/// in the text colour (the web's `currentColor`).
pub fn icon(name: &str, size: f32) -> FrameIcon {
    FrameIcon(svg().path(SharedString::from(format!("frame/icons/{name}.svg"))).size(px(size)).flex_none())
}

/// An icon that takes the colour of the text around it unless it is given
/// one: GPUI's `svg()` paints only with a colour set on itself.
#[derive(IntoElement)]
pub struct FrameIcon(Svg);

impl FrameIcon {
    /// Scale, turn or fade the glyph (lane motion: `presence::icon_swap`).
    pub fn transform(mut self, t: gpui::Transformation) -> Self {
        self.0 = self.0.with_transformation(t);
        self
    }
}

impl Styled for FrameIcon {
    fn style(&mut self) -> &mut gpui::StyleRefinement {
        self.0.style()
    }
}

impl gpui::RenderOnce for FrameIcon {
    fn render(mut self, window: &mut Window, _cx: &mut App) -> impl IntoElement {
        if self.0.style().text.color.is_none() {
            let inherited = window.text_style().color;
            self.0 = self.0.text_color(inherited);
        }
        self.0
    }
}

/// The web's `initialsText`: the letter each word is known by, at most two;
/// an Arabic word by the letter after its article; Arabic letters kept apart
/// by a zero-width non-joiner.
pub fn initials(input: &str) -> String {
    zrzur_logic::common::initials::initials_text(input, 2)
}

/// A rounded-square picture as the web's `Avatar shape="rounded-square"`:
/// the image, else the initials on `surface-container-low`. The web draws it
/// in a 32-unit box, so radius 10 and type 12 px scale with the size.
pub fn square_avatar(url: Option<String>, name: &str, size: f32) -> AnyElement {
    square_avatar_on(url, name, size, tok::bg_sidebar())
}

/// (lane detailA) A server's icon, everywhere: a circle (Maher, 2026-12-15:
/// server icons are round in the rail, tabs, headers, invites and cards),
/// the image, else the initials on `surface-container-low`.
pub fn server_icon(url: Option<String>, name: &str, size: f32) -> AnyElement {
    server_icon_on(url, name, size, tok::bg_sidebar())
}

/// [`server_icon`] on another fallback colour.
pub fn server_icon_on(url: Option<String>, name: &str, size: f32, fallback_bg: gpui::Hsla) -> AnyElement {
    let k = size / 32.;
    match url {
        Some(u) => img(SharedString::from(u))
            .size(px(size))
            .flex_none()
            .rounded_full()
            .object_fit(gpui::ObjectFit::Cover)
            .into_any_element(),
        None => div()
            .size(px(size))
            .flex_none()
            .rounded_full()
            .bg(fallback_bg)
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(12. * k))
            .line_height(px(12. * k))
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .text_color(tok::fg_primary())
            .child(crate::ui::dir_text::auto_line(initials(name)))
            .into_any_element(),
    }
}

/// `square_avatar` where the page sets `surface-container-low` to another
/// colour (the home page's server tiles use `--z-bg-raised`).
pub fn square_avatar_on(url: Option<String>, name: &str, size: f32, fallback_bg: gpui::Hsla) -> AnyElement {
    let k = size / 32.;
    let radius = px(10. * k);
    match url {
        Some(u) => img(SharedString::from(u))
            .size(px(size))
            .flex_none()
            .rounded(radius)
            .object_fit(gpui::ObjectFit::Cover)
            .into_any_element(),
        None => div()
            .size(px(size))
            .flex_none()
            .rounded(radius)
            .overflow_hidden()
            .bg(fallback_bg)
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(12. * k))
            .line_height(px(12. * k))
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .text_color(tok::fg_primary())
            // the web draws them in the page's direction: «زرزور Native» is
            // "Nز" in Arabic, "زN" in English (lane rtlfix)
            .child(crate::ui::dir_text::auto_line(initials(name)))
            .into_any_element(),
    }
}

use gpui::StyledImage as _;

/// What the centre of the title bar shows for the current route (the web's
/// `usePlaceLabel`): a picture or an icon, and a name.
enum Place {
    Picture { url: Option<String>, name: String },
    /// (lane rtlfix) a group: `GroupPicture` (initials on primary)
    Group { id: String, url: Option<String>, name: String },
    Icon { icon: &'static str, name: String },
}

fn place(s: &AppState) -> Place {
    if let Some(server) = s.current_server().and_then(|id| s.store.servers.get(id)) {
        let url = server.icon.as_ref().and_then(|f| super::avatar::file_url(s, f));
        return Place::Picture { url, name: server.name.clone() };
    }
    match &s.route {
        Route::Conversation(id) => match s.store.channels.get(id) {
            Some(v0::Channel::SavedMessages { .. }) => Place::Icon { icon: "notebook", name: t("Saved notes").into_owned() },
            Some(ch @ v0::Channel::DirectMessage { .. }) => {
                let partner = s.store.dm_partner(ch);
                let name = partner.map(|u| crate::ui::people::name_in(&s.store, &u.id, None)).unwrap_or_default();
                let url = partner.and_then(|u| super::avatar::user_avatar(s, &u.id, None));
                Place::Picture { url, name }
            }
            Some(v0::Channel::Group { id, name, icon, .. }) => {
                let url = icon.as_ref().and_then(|f| super::avatar::file_url(s, f));
                Place::Group { id: id.clone(), url, name: name.clone() }
            }
            _ => Place::Icon { icon: "house", name: t("Home").into_owned() },
        },
        Route::Friends => Place::Icon { icon: "users", name: t("Friends").into_owned() },
        Route::MyEvents => Place::Icon { icon: "calendar", name: t("My events").into_owned() },
        Route::Badges => Place::Icon { icon: "medal", name: t("Zrzur badges").into_owned() },
        Route::Discover => Place::Icon { icon: "compass", name: t("Discover").into_owned() },
        Route::Teams => Place::Icon { icon: "users-three", name: t("Teams").into_owned() },
        Route::Designs { path } if path.first().is_some_and(|p| p == "studio") => {
            Place::Icon { icon: "upload-simple", name: t("Creator Studio").into_owned() }
        }
        Route::Designs { .. } => Place::Icon { icon: "palette", name: t("Designs").into_owned() },
        Route::Developers { .. } => Place::Icon { icon: "code", name: t("Developer Portal").into_owned() },
        Route::Leagues { .. } => Place::Icon { icon: "trophy", name: t("Leagues").into_owned() },
        Route::Browse { .. } => Place::Icon { icon: "globe", name: t("Browse").into_owned() },
        Route::Video { .. } => Place::Icon { icon: "video-camera", name: t("Video").into_owned() },
        Route::EventLink { .. } | Route::EventInvitation { .. } => Place::Icon { icon: "calendar", name: t("Events").into_owned() },
        _ => Place::Icon { icon: "house", name: t("Home").into_owned() },
    }
}

/// The bar across the top of the window (32 px, `--z-bg-frame`): the mark
/// at the start, where you are in the centre (13 px / 600), or that Zrzur
/// is reconnecting; the window's buttons at the end (44 px each).
/// `bare`: window buttons only (the sign-in pages).
pub fn title_bar(state: Option<&AppState>, reconnecting: Option<SharedString>, bg: Hsla, window: &Window, cx: &App) -> impl IntoElement {
    let centre: AnyElement = match (reconnecting, state) {
        (Some(text), _) => crate::ui::kit::hrow()
            .gap(px(8.))
            .text_size(px(13.))
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .text_color(tok::fg_primary())
            .child(
                div()
                    .size(px(12.))
                    .rounded_full()
                    .border(px(2.))
                    .border_color(tok::fg_primary().opacity(0.22)),
            )
            .child(crate::ui::dir_text::says_line(&text))
            .into_any_element(),
        (None, Some(s)) => {
            let (pic, name): (AnyElement, String) = match place(s) {
                Place::Picture { url, name } => (server_icon(url, &name, 18.), name),
                Place::Group { id, url, name } => (super::avatar::chat_picture(s, &id, url, &name, 18.), name),
                Place::Icon { icon: i, name } => {
                    (div().text_color(tok::icon_muted()).child(icon(i, 16.)).into_any_element(), name)
                }
            };
            // (lane rtlfix) Titlebar.tsx Context: a row of the page's direction,
            // the name `dir="auto"` with "…" on its end side
            let arabic = crate::ui::dir_text::has_arabic(&name);
            crate::ui::kit::hrow()
                .gap(px(8.))
                .min_w_0()
                .text_size(px(13.))
                .line_height(px(19.5))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(tok::fg_primary())
                .child(pic)
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .when(arabic, |d| d.flex().when(super::is_rtl(), |d| d.justify_end()))
                        .child(crate::ui::dir_text::auto_one(&name)),
                )
                .into_any_element()
        }
        (None, None) => div().into_any_element(),
    };

    let maximised = window.is_maximized();
    // (lane voicex) in-app tabs: the tab bar takes the mark's and the centre's place
    // (lane screens) not on phones: the strip has no room there (the place
    // shows in the header instead)
    let strip = state.filter(|_| !crate::ui::screens::phone()).and_then(|_| crate::ui::tabs::strip::render(window, cx));
    let has_strip = strip.is_some();
    let control = |id: &'static str, area: WindowControlArea, name: &'static str, size: f32, close: bool| {
        div()
            .id(id)
            .w(px(44.))
            .h_full()
            .flex()
            .items_center()
            .justify_center()
            .text_color(tok::fg_secondary())
            .window_control_area(area)
            .when(close, |d| d.hover(|d| d.bg(c(0xE81123)).text_color(gpui::white())))
            .when(!close, |d| d.hover(|d| d.bg(tok::nav_hover()).text_color(tok::fg_primary())))
            .child(icon(name, size))
    };

    // the bar is the drag area; the window's buttons sit beside it, never
    // inside it (the first control area hit wins)
    div()
        .id("title-bar")
        .relative()
        .flex_none()
        .w_full()
        // Titlebar.tsx `data-tabs`: a taller row (42 px) once tabs are on, so
        // the 32 px tabs keep 5 px above and under (lane detailA)
        .h(px(if has_strip { 42. } else { 32. }))
        .flex()
        .items_center()
        .bg(bg)
        .when(super::is_rtl(), |d| d.flex_row_reverse())
        .children(strip)
        .child(
            div()
                .id("title-drag")
                .flex_1()
                .when(has_strip, |d| d.flex_none().w(px(40.)))
                .h_full()
                .flex()
                .items_center()
                .when(super::is_rtl(), |d| d.flex_row_reverse())
                .window_control_area(WindowControlArea::Drag)
                // the mark at the start, 24 px with 12 px on each side
                .when(!has_strip, |d| d.child(
                    img("frame/titlebar-mark.png")
                        .size(px(24.))
                        .flex_none()
                        .mx(px(12.))
                        .rounded_full()
                        .object_fit(gpui::ObjectFit::Contain),
                )),
        )
        .child(
            crate::ui::kit::hrow()
                .h_full()
                .flex_none()
                .children(crate::platform::update::title_bar_button(cx))
                .child(control("win-min", WindowControlArea::Min, "minus", 16., false))
                .child(control(
                    "win-max",
                    WindowControlArea::Max,
                    if maximised { "window-restore" } else { "square" },
                    14.,
                    false,
                ))
                .child(control("win-close", WindowControlArea::Close, "x", 16., true)),
        )
        // the centre, on the middle of the window whatever the sides hold
        .when(!has_strip, |d| d.child(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(div().max_w(window.viewport_size().width * 0.5).child(centre)),
        ))
}

/// Labels of the window buttons (for tooltips one day; kept with the bar).
#[allow(dead_code)]
pub fn control_labels() -> [String; 3] {
    [t("Minimise").into_owned(), t("Maximise").into_owned(), t("Close").into_owned()]
}

#[allow(dead_code)]
fn _unused(_: SharedString) {}

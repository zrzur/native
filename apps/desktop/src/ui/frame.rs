//! The window's frame, as the web draws it: the frame tokens (`--z-*` of
//! `components/ui/themes/zrzurTheme.ts`, dark "Midnight Pulse"), the web's
//! icons (Hugeicons, outline weight 1.5) and the title bar
//! (`components/app/interface/desktop/Titlebar.tsx` + `placeLabel.ts`).

use gpui::{
    AnyElement, App, Hsla, InteractiveElement, IntoElement, ParentElement, Rgba, SharedString,
    StatefulInteractiveElement as _, Styled, Svg, Window, WindowControlArea, div, img,
    prelude::FluentBuilder, px, rgb, svg,
};
use zrzur_core::models as v0;
use zrzur_i18n::t;

use crate::state::{AppState, Route};

fn c(hex: u32) -> Hsla {
    Hsla::from(Rgba::from(rgb(hex)))
}

fn white(alpha: f32) -> Hsla {
    gpui::white().opacity(alpha)
}

/// The frame's colours by their web token names: `zrzur_ui_kit::tok` (K38 split).
pub use zrzur_ui_kit::tok;

pub use crate::theme::tokens::mix_straight as mix; // (lane infra) color-mix, alpha mixed too

/// One of the web's icons (`assets/frame/icons/<name>.svg`), `size` px,
/// in the text colour (the web's `currentColor`).
pub fn icon(name: &str, size: f32) -> FrameIcon {
    FrameIcon(
        svg()
            .path(SharedString::from(format!("frame/icons/{name}.svg")))
            .size(px(size))
            .flex_none(),
    )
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

/// The web's `initialsText` (in the kit).
pub use zrzur_ui_kit::avatar::initials;

/// A rounded-square picture as the web's `Avatar shape="rounded-square"`:
/// the image, else the initials on `surface-container-low`. The web draws it
/// in a 32-unit box, so radius 10 and type 12 px scale with the size.
pub fn square_avatar(url: Option<String>, name: &str, size: f32) -> AnyElement {
    square_avatar_on(url, name, size, tok::bg_sidebar())
}

/// The corner of a server's rounded square, as a share of its size: the
/// Zrzur button at the top of the rail (48 px, radius 14). Maher,
/// 2026-12-18: every server icon is shaped like that button, not a circle.
pub const SERVER_CORNER: f32 = 14. / 48.;

/// The corner radius of a server icon `size` px wide ([`SERVER_CORNER`]).
pub fn server_radius(size: f32) -> gpui::Pixels {
    px(size * SERVER_CORNER)
}

/// A server's icon, everywhere (rail, tabs, headers, invites, cards): a
/// rounded square like the Zrzur button at the top of the rail
/// ([`server_radius`]), the image clipped to it, else the initials on
/// `surface-container-low`.
pub fn server_icon(url: Option<String>, name: &str, size: f32) -> AnyElement {
    server_icon_on(url, name, size, tok::bg_sidebar())
}

/// [`server_icon`] on another fallback colour.
pub fn server_icon_on(
    url: Option<String>,
    name: &str,
    size: f32,
    fallback_bg: gpui::Hsla,
) -> AnyElement {
    picture(url, name, size, fallback_bg, server_radius(size))
}

/// A person's (or a chat's) picture where it sits among server icons (the
/// rail's unread conversations, a DM's place in the title bar): it stays a
/// circle, as every user avatar.
pub fn round_icon(url: Option<String>, name: &str, size: f32) -> AnyElement {
    picture(url, name, size, tok::bg_sidebar(), px(size / 2.))
}

/// The image clipped to `radius`, else the initials on `fallback_bg`.
fn picture(
    url: Option<String>,
    name: &str,
    size: f32,
    fallback_bg: gpui::Hsla,
    radius: gpui::Pixels,
) -> AnyElement {
    let k = size / 32.;
    match url {
        Some(u) => img(SharedString::from(crate::image_cache::fit_shown(
            &u, size, size,
        )))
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
            .child(crate::ui::dir_text::auto_line(initials(name)))
            .into_any_element(),
    }
}

/// `square_avatar` where the page sets `surface-container-low` to another
/// colour (the home page's server tiles use `--z-bg-raised`).
pub fn square_avatar_on(
    url: Option<String>,
    name: &str,
    size: f32,
    fallback_bg: gpui::Hsla,
) -> AnyElement {
    let k = size / 32.;
    let radius = px(10. * k);
    match url {
        Some(u) => img(SharedString::from(crate::image_cache::fit_shown(
            &u, size, size,
        )))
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
    Picture {
        url: Option<String>,
        name: String,
        round: bool,
    },
    /// (lane rtlfix) a group: `GroupPicture` (initials on primary)
    Group {
        id: String,
        url: Option<String>,
        name: String,
    },
    Icon {
        icon: &'static str,
        name: String,
    },
}

fn place(s: &AppState) -> Place {
    if let Some(server) = s.current_server().and_then(|id| s.store.servers.get(id)) {
        let url = server
            .icon
            .as_ref()
            .and_then(|f| super::avatar::file_url(s, f));
        return Place::Picture {
            url,
            name: server.name.clone(),
            round: false,
        };
    }
    match &s.route {
        Route::Conversation(id) => match s.store.channels.get(id) {
            Some(v0::Channel::SavedMessages { .. }) => Place::Icon {
                icon: "notebook",
                name: t("Saved notes").into_owned(),
            },
            Some(ch @ v0::Channel::DirectMessage { .. }) => {
                let partner = s.store.dm_partner(ch);
                let name = partner
                    .map(|u| crate::ui::people::name_in(&s.store, &u.id, None))
                    .unwrap_or_default();
                let url = partner.and_then(|u| super::avatar::user_avatar(s, &u.id, None));
                Place::Picture {
                    url,
                    name,
                    round: true,
                }
            }
            Some(v0::Channel::Group { id, name, icon, .. }) => {
                let url = icon.as_ref().and_then(|f| super::avatar::file_url(s, f));
                Place::Group {
                    id: id.clone(),
                    url,
                    name: name.clone(),
                }
            }
            _ => Place::Icon {
                icon: "house",
                name: t("Home").into_owned(),
            },
        },
        Route::Friends => Place::Icon {
            icon: "users",
            name: t("Friends").into_owned(),
        },
        Route::MyEvents => Place::Icon {
            icon: "calendar",
            name: t("My events").into_owned(),
        },
        Route::Badges => Place::Icon {
            icon: "medal",
            name: t("Zrzur badges").into_owned(),
        },
        Route::Discover => Place::Icon {
            icon: "compass",
            name: t("Discover").into_owned(),
        },
        Route::Teams => Place::Icon {
            icon: "users-three",
            name: t("Teams").into_owned(),
        },
        Route::Designs { path } if path.first().is_some_and(|p| p == "studio") => Place::Icon {
            icon: "upload-simple",
            name: t("Creator Studio").into_owned(),
        },
        Route::Designs { .. } => Place::Icon {
            icon: "palette",
            name: t("Designs").into_owned(),
        },
        Route::Developers { .. } => Place::Icon {
            icon: "code",
            name: t("Developer Portal").into_owned(),
        },
        Route::Leagues { .. } => Place::Icon {
            icon: "trophy",
            name: t("Leagues").into_owned(),
        },
        Route::Browse { .. } => Place::Icon {
            icon: "globe",
            name: t("Browse").into_owned(),
        },
        Route::Video { .. } => Place::Icon {
            icon: "play",
            name: t("Video").into_owned(),
        },
        Route::DiscordMove => Place::Icon {
            icon: "sign-in",
            name: t("Move your server from Discord").into_owned(),
        },
        Route::EventLink { .. } | Route::EventInvitation { .. } => Place::Icon {
            icon: "calendar",
            name: t("Events").into_owned(),
        },
        _ => Place::Icon {
            icon: "house",
            name: t("Home").into_owned(),
        },
    }
}

/// The bar across the top of the window (32 px, `--z-bg-frame`): the mark
/// at the start, where you are in the centre (13 px / 600), or that Zrzur
/// is reconnecting; the window's buttons at the end (44 px each).
/// `bare`: window buttons only (the sign-in pages).
pub fn title_bar(
    state: Option<&AppState>,
    whole: Option<&gpui::Entity<AppState>>,
    reconnecting: Option<SharedString>,
    bg: Hsla,
    window: &Window,
    cx: &App,
) -> impl IntoElement {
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
            let at = if super::voice_mode::on() {
                Place::Icon {
                    icon: "headphones",
                    name: t("Zrzur Voice").into_owned(),
                }
            } else {
                place(s)
            };
            let (pic, name): (AnyElement, String) = match at {
                Place::Picture {
                    url,
                    name,
                    round: false,
                } => (server_icon(url, &name, 18.), name),
                Place::Picture {
                    url,
                    name,
                    round: true,
                } => (round_icon(url, &name, 18.), name),
                Place::Group { id, url, name } => {
                    (super::avatar::chat_picture(s, &id, url, &name, 18.), name)
                }
                Place::Icon { icon: i, name } => (
                    div()
                        .text_color(tok::icon_muted())
                        .child(icon(i, 16.))
                        .into_any_element(),
                    name,
                ),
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
                        .when(arabic, |d| {
                            d.flex().when(super::is_rtl(), |d| d.justify_end())
                        })
                        .child(crate::ui::dir_text::auto_one(&name)),
                )
                .into_any_element()
        }
        (None, None) => div().into_any_element(),
    };

    // (lane voicex) in-app tabs: the tab bar takes the mark's and the centre's place
    // (lane screens) not on phones: the strip has no room there (the place
    // shows in the header instead)
    let strip = state
        .filter(|_| !crate::ui::screens::phone())
        .and_then(|_| crate::ui::tabs::strip::render(window, cx));
    let small = super::voice_mode::on();
    // both only for who turned them on: streamer mode's sign while the mode
    // is on (in Zrzur Voice's small window too), Zrzur Voice's button once it
    // is turned on in Settings
    let sign = state
        .filter(|_| super::voice::streamer::on())
        .map(|_| super::voice::streamer::button(window));
    let voice = state
        .filter(|_| {
            !small && super::voice_mode::wanted() && window.viewport_size().width > px(600.)
        })
        .and(whole)
        .map(|whole| voice_button(whole.clone()));
    let tools = (sign.is_some() || voice.is_some()).then(|| {
        crate::ui::kit::hrow()
            .h_full()
            .flex_none()
            .children(sign)
            .children(voice)
            .into_any_element()
    });
    bar(centre, strip, true, tools, !small, bg, window, cx)
}

/// One of our buttons beside the window's own: the same box, icon size and
/// colours as Minimise and Close, so the row reads as one.
pub fn title_tool(
    id: &'static str,
    glyph: &'static str,
    colour: Hsla,
    over: Hsla,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex_none()
        .w(px(44.))
        .h_full()
        .flex()
        .items_center()
        .justify_center()
        .text_color(colour)
        .hover(move |d| d.bg(tok::nav_hover()).text_color(over))
        .active(|d| d.opacity(0.85))
        .child(icon(glyph, 16.))
}

/// The button that turns the window into Zrzur Voice, beside the window's own
fn voice_button(state: gpui::Entity<AppState>) -> AnyElement {
    title_tool(
        "title-voice",
        "headphones",
        tok::fg_secondary(),
        tok::fg_primary(),
    )
    .tooltip(crate::ui::kit::tooltip::tooltip(super::voice_switch::hint(
        t("Only your voice channels and your call, in a small window that uses less memory")
            .into_owned(),
        super::voice_switch::Action::Switch,
    )))
    .on_click(move |_, window, cx| {
        let state = state.clone();
        window.defer(cx, move |window, cx| {
            super::voice_mode::set(true, &state, window, cx)
        });
    })
    .into_any_element()
}

/// The bar of a window beside the main one (a side window, the call): the
/// main window's bar, its place in the centre, the same three buttons; no
/// update button and no tabs. Nothing when the system draws the frame
/// ("Zrzur title bar" off).
pub fn window_bar(centre: AnyElement, window: &Window, cx: &App) -> Option<AnyElement> {
    crate::desktop::started().custom_frame.then(|| {
        let sign = super::voice::streamer::on().then(|| super::voice::streamer::button(window));
        bar(centre, None, false, sign, true, tok::bg_frame(), window, cx).into_any_element()
    })
}

/// `WindowOptions` for such a window: drawn by us like the main window
/// (`TitleBar::window_options`), unless the system draws the frames.
pub fn window_options(options: gpui::WindowOptions) -> gpui::WindowOptions {
    if !crate::desktop::started().custom_frame {
        return options;
    }
    let title = options.titlebar.as_ref().and_then(|t| t.title.clone());
    gpui::WindowOptions {
        titlebar: Some(gpui::TitlebarOptions {
            title,
            ..gpui_component::TitleBar::title_bar_options()
        }),
        app_owns_titlebar_drag: true,
        ..options
    }
}

/// The place of a side window in its bar's centre, as the main window's.
pub fn place_centre(s: &AppState, path: &str) -> AnyElement {
    let l = crate::ui::tabs::label(s, path, false);
    let pic: AnyElement = match (&l.image, l.icon) {
        (Some(url), _)
            if l.server_name.is_some()
                || matches!(crate::ui::tabs::path_route(path), Route::Server(_)) =>
        {
            server_icon(url.clone(), &l.name, 18.)
        }
        (Some(url), _) => round_icon(url.clone(), &l.name, 18.),
        (None, Some(i)) => div()
            .text_color(tok::icon_muted())
            .child(icon(i, 16.))
            .into_any_element(),
        (None, None) => div().into_any_element(),
    };
    let name = match &l.server_name {
        Some(sv) => format!("{} · {sv}", l.name),
        None => l.name.clone(),
    };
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
                .child(crate::ui::dir_text::auto_one(&name)),
        )
        .into_any_element()
}

/// A Mac: the system draws its close, minimise and zoom buttons over our
/// bar, on the left whatever the language, so the bar draws none and keeps
/// their place free. (`ZRZUR_FRAME=mac`: a debug build shows it anywhere.)
pub fn mac_frame() -> bool {
    #[cfg(debug_assertions)]
    {
        static ASKED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        if *ASKED.get_or_init(|| std::env::var("ZRZUR_FRAME").is_ok_and(|v| v == "mac")) {
            return true;
        }
    }
    cfg!(target_os = "macos")
}

/// The place of the Mac's own three buttons (9 px in, 14 px each, 6 px
/// apart) with the same room after them.
const MAC_BUTTONS: f32 = 72.;

/// The Mac's buttons in the middle of a bar this high.
fn mac_buttons(height: f32, window: &Window) -> AnyElement {
    #[cfg(target_os = "macos")]
    {
        thread_local! {
            /// the bar's height each window's buttons were placed for
            static PLACED: std::cell::RefCell<std::collections::HashMap<gpui::WindowId, f32>> = std::cell::RefCell::new(std::collections::HashMap::new());
        }
        let id = window.window_handle().window_id();
        if PLACED.with(|p| p.borrow_mut().insert(id, height)) != Some(height) {
            window.set_traffic_light_position(gpui::point(px(12.), px((height - 14.) / 2.)));
        }
        return div()
            .flex_none()
            .w(px(MAC_BUTTONS))
            .h_full()
            .into_any_element();
    }
    // a picture of them, for the debug look on another system
    #[cfg(not(target_os = "macos"))]
    let _ = window;
    #[cfg(not(target_os = "macos"))]
    div()
        .flex_none()
        .w(px(MAC_BUTTONS))
        .h_full()
        .pl(px(12.))
        .flex()
        .items_center()
        .gap(px(6.))
        .children(
            [0xFF5F57, 0xFEBC2E, 0x28C840].map(|dot| div().size(px(14.)).rounded_full().bg(c(dot))),
        )
        .into_any_element()
}

thread_local! {
    /// The bar is pressed: the next move of the pointer moves the window
    static PRESSED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Makes `area` move the window (and a double click do what the system does
/// with one). Windows does both itself for a `Drag` area; macOS and Linux
/// leave them to the app.
pub fn drags_window(area: gpui::Stateful<gpui::Div>) -> gpui::Stateful<gpui::Div> {
    let area = area.window_control_area(WindowControlArea::Drag);
    if cfg!(windows) {
        return area;
    }
    area.on_mouse_down(gpui::MouseButton::Left, |e, window, _| {
        if window.default_prevented() {
            return;
        }
        if e.click_count == 2 {
            PRESSED.set(false);
            if cfg!(target_os = "macos") {
                // zoom, minimise or nothing, as System Settings says
                window.titlebar_double_click();
            } else {
                window.zoom_window();
            }
        } else {
            PRESSED.set(true);
        }
    })
    .on_mouse_up(gpui::MouseButton::Left, |_, _, _| PRESSED.set(false))
    .on_mouse_move(|e, window, _| {
        let pressed = PRESSED.take();
        if pressed && e.pressed_button == Some(gpui::MouseButton::Left) {
            window.start_window_move();
        }
    })
}

type ShouldClose = std::rc::Rc<dyn Fn(&mut Window, &mut App) -> bool>;

thread_local! {
    /// What each window asks before it closes ([`on_close`])
    static CLOSING: std::cell::RefCell<std::collections::HashMap<gpui::WindowId, ShouldClose>> = std::cell::RefCell::new(std::collections::HashMap::new());
}

/// `on_window_should_close`, also asked when our own Close button is
/// pressed where the system does not do it for us (Linux).
pub fn on_close(
    window: &mut Window,
    cx: &App,
    ask: impl Fn(&mut Window, &mut App) -> bool + 'static,
) {
    let ask: ShouldClose = std::rc::Rc::new(ask);
    CLOSING.with(|c| {
        c.borrow_mut()
            .insert(window.window_handle().window_id(), ask.clone())
    });
    window.on_window_should_close(cx, move |window, cx| ask(window, cx));
}

/// Our Close button, pressed (Linux), or Command+W on a Mac.
pub fn close(window: &mut Window, cx: &mut App) {
    let id = window.window_handle().window_id();
    let ask = CLOSING.with(|c| c.borrow().get(&id).cloned());
    if ask.is_none_or(|ask| ask(window, cx)) {
        CLOSING.with(|c| c.borrow_mut().remove(&id));
        window.remove_window();
    }
}

#[allow(clippy::too_many_arguments)]
fn bar(
    centre: AnyElement,
    strip: Option<AnyElement>,
    main: bool,
    voice: Option<AnyElement>,
    can_maximise: bool,
    bg: Hsla,
    window: &Window,
    cx: &App,
) -> impl IntoElement {
    let maximised = window.is_maximized();
    let mac = mac_frame();
    // full screen: the Mac hides its buttons
    let mac_place = |on: bool, height: f32| {
        (mac && on && !window.is_fullscreen()).then(|| mac_buttons(height, window))
    };
    let has_strip = strip.is_some();
    let control =
        |id: &'static str, area: WindowControlArea, name: &'static str, size: f32, close: bool| {
            div()
                .id(id)
                .w(px(44.))
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .text_color(tok::fg_secondary())
                .window_control_area(area)
                // Windows presses its control areas itself; Linux leaves it to us
                .when(cfg!(not(windows)), |d| {
                    d.on_click(move |_, window, cx| match area {
                        WindowControlArea::Min => window.minimize_window(),
                        WindowControlArea::Max => window.zoom_window(),
                        WindowControlArea::Close => self::close(window, cx),
                        _ => {}
                    })
                })
                .when(close, |d| {
                    d.hover(|d| d.bg(c(0xE81123)).text_color(gpui::white()))
                })
                .when(!close, |d| {
                    d.hover(|d| d.bg(tok::nav_hover()).text_color(tok::fg_primary()))
                })
                .child(icon(name, size))
        };

    // the bar is the drag area; the window's buttons sit beside it, never
    // inside it (the first control area hit wins)
    let height = if has_strip { 42. } else { 32. };
    div()
        .id("title-bar")
        .relative()
        .flex_none()
        .w_full()
        // Titlebar.tsx `data-tabs`: a taller row (42 px) once tabs are on, so
        // the 32 px tabs keep 5 px above and under (lane detailA)
        .h(px(height))
        .flex()
        .items_center()
        .bg(bg)
        .when(super::is_rtl(), |d| d.flex_row_reverse())
        // the row runs from the page's start; the Mac's buttons are left
        .children(mac_place(!super::is_rtl(), height))
        .children(strip)
        .child(
            drags_window(div().id("title-drag"))
                .flex_1()
                .when(has_strip, |d| d.flex_none().w(px(40.)))
                .h_full()
                .flex()
                .items_center()
                .when(super::is_rtl(), |d| d.flex_row_reverse())
                // the mark at the start, 24 px with 12 px on each side
                .when(!has_strip, |d| {
                    d.child(crate::ui::kit::icon::brand_mark(24.).mx(px(12.)))
                }),
        )
        .child(
            crate::ui::kit::hrow()
                .h_full()
                .flex_none()
                .children(
                    main.then(|| crate::platform::update::title_bar_button(cx))
                        .flatten(),
                )
                .children(voice)
                .when(!mac, |d| {
                    d.child(control(
                        "win-min",
                        WindowControlArea::Min,
                        "minus",
                        16.,
                        false,
                    ))
                    .when(can_maximise, |d| {
                        d.child(control(
                            "win-max",
                            WindowControlArea::Max,
                            if maximised {
                                "window-restore"
                            } else {
                                "square"
                            },
                            14.,
                            false,
                        ))
                    })
                    .child(control(
                        "win-close",
                        WindowControlArea::Close,
                        "x",
                        16.,
                        true,
                    ))
                }),
        )
        .children(mac_place(super::is_rtl(), height))
        // the centre, on the middle of the window whatever the sides hold; in
        // a narrow window after the mark, clear of the buttons
        .when(!has_strip, |d| {
            d.child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .flex()
                    .items_center()
                    .map(|d| {
                        match (
                            !mac && can_maximise && window.viewport_size().width <= px(600.),
                            super::is_rtl(),
                        ) {
                            (false, _) => d.justify_center(),
                            (true, false) => d.pl(px(48.)),
                            (true, true) => d.justify_end().pr(px(48.)),
                        }
                    })
                    .child(
                        div()
                            .max_w(window.viewport_size().width * 0.5)
                            .child(centre),
                    ),
            )
        })
}

/// Labels of the window buttons (for tooltips one day; kept with the bar).
#[allow(dead_code)]
pub fn control_labels() -> [String; 3] {
    [
        t("Minimise").into_owned(),
        t("Maximise").into_owned(),
        t("Close").into_owned(),
    ]
}

#[allow(dead_code)]
fn _unused(_: SharedString) {}

#[cfg(test)]
mod icon_tests {
    /// A name without a drawing shows nothing and says nothing: the title
    /// bar's icons must all be in the app's files.
    #[test]
    fn every_place_has_its_drawing() {
        let mut seen = 0;
        // however the code is laid out: one space between its words
        let source = include_str!("frame.rs");
        let source = source.split_whitespace().collect::<Vec<_>>().join(" ");
        let table = include_str!("../assets.rs").replace('(', "( ");
        let table = table.split_whitespace().collect::<Vec<_>>().join(" ");
        for part in source.split("Place::Icon { icon: \"").skip(1) {
            let name = part.split('"').next().unwrap_or_default();
            if name.is_empty() || !name.chars().all(|c| c.is_ascii_lowercase() || c == '-') {
                continue; // this test's own text
            }
            // the table the app draws from (assets.rs), not the folder
            let line = format!("( \"frame/icons/{name}.svg\",");
            assert!(
                table.contains(&line),
                "no drawing for {name}"
            );
            seen += 1;
        }
        assert!(seen > 10, "only {seen} places found");
    }
}

//! Zrzur for desktop, native: GPUI on the Zrzur Rust core.
//!
//! Start: `zrzur [--api <url>]` (default `https://api.zrzur.com`, or the
//! `ZRZUR_API` variable; a saved account keeps its own server).

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(debug_assertions)]
mod devtools;
#[cfg(debug_assertions)]
mod features_dev;
mod assets;
mod errors;
use zrzur_ui_kit::image_cache; // (K38 split) in the kit crate
mod startup;
mod redraw;
mod controls;
mod game_mode;
mod logic;
mod media;
mod desktop;
// (lane e2ee) end-to-end encryption (0023)
mod e2ee;
mod notify;
mod overlay;
// (lane parity) back/forward, zoom, window place, toasts, taskbar, idle, crash notice, call pop-out
mod parity;
mod platform;
mod runtime;
mod session;
// (lane accounts) several accounts: what a switch forgets and keeps
mod accounts;
mod state;
// (G-194, G-195) username and age steps after signing in
mod signin;
mod subscribers;
// the design tokens live in crates/zrzur-design (K38 split); `crate::theme::…` paths keep working
use zrzur_design as theme;
mod ui;
mod sysevents;
mod voice;
mod wake;

use gpui::prelude::*;
use gpui::{App, AppContext, Bounds, TitlebarOptions, WindowOptions, px, size};
use gpui_component::{Root, TitleBar};

pub const DEFAULT_API: &str = "https://api.zrzur.com";

/// (secfix) The start arguments, split: options only before a link
/// (`zrzur_core::links::command_line`), so a link cannot add `--api`.
pub fn command_line() -> zrzur_core::links::CommandLine {
    zrzur_core::links::command_line(std::env::args().skip(1))
}

/// `--api <url>` / `ZRZUR_API`: kept for people who host their own server.
/// Another server than Zrzur's is always named on the sign-in page, and
/// the first sign-in there asks once (ui/login.rs). Without either, the
/// server last chosen on the sign-in page (ui/login_server.rs).
fn api_from_args() -> String {
    let chosen = command_line().value("--api").map(str::to_owned);
    let chosen = chosen.or_else(|| std::env::var("ZRZUR_API").ok());
    match chosen {
        // https, or http on this computer only (the token goes there)
        Some(url) if zrzur_core::net_policy::api_url_allowed(&url) => url,
        Some(_) => {
            log::warn!("api: the address given is not https (nor this computer); using the default");
            DEFAULT_API.to_owned()
        }
        None => session::load_sign_in_server().unwrap_or_else(|| DEFAULT_API.to_owned()),
    }
}

fn main() {
    // (lane infra) this exe started as the crash monitor: serve, then end
    if platform::minidump::serve_if_monitor() {
        return;
    }
    // (K38 split) what the kit crate asks of the app, before anything draws
    ui::kit::install_host();
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn,zrzur=info")).init();
    startup::begin();
    // the instance config as last answered opens the socket at once (startup)
    zrzur_core::session::config_cache::set_dir(session::data_dir());
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    // crash log, one copy at a time (a second start hands over its link), app id
    // (lane overlay) a restart waits for the old copy to end (desktop/mod.rs)
    desktop::wait_if_relaunched();
    if !platform::early() {
        return;
    }
    startup::mark("crash log, single instance");
    let handle = runtime::runtime().handle().clone();
    startup::mark("tokio runtime");
    session::accept_plain_servers();
    let api = api_from_args();

    // before the first window, so a start in Zrzur Voice never loads the
    // graphics card's driver
    ui::voice_mode::draw_way(false);
    let app = gpui_platform::application()
        .with_assets(assets::Assets)
        .with_http_client(runtime::ReqwestHttp::new(handle));
    // (lane xplat) macOS hands `zrzur://` links over as Apple Events
    app.on_open_urls(platform::links::from_system);
    // the Dock icon, clicked while no window shows
    #[cfg(target_os = "macos")]
    app.on_reopen(desktop::mac::reopen);
    app.run(move |cx: &mut App| {
            startup::mark("GPUI platform up");
            gpui_component::init(cx);
            startup::mark("gpui-component init");
            // the caret stops blinking 5 s after the last key, as Windows' own
            // caret does: an idle window then draws nothing (perf)
            gpui_component::Theme::global_mut(cx).cursor_blink =
                gpui_component::input::CursorBlink::default().with_idle_timeout(std::time::Duration::from_secs(5));
            cx.text_system()
                .add_fonts(theme::FONT_FILES.iter().map(|f| std::borrow::Cow::Borrowed(*f)).collect())
                .expect("bundled fonts load");
            startup::mark("fonts loaded");
            ui::init(cx);
            startup::mark("ui init");
            notify::init();
            logic::init(cx);
            parity::init(cx);
            #[cfg(target_os = "macos")]
            desktop::mac::init(cx);
            #[cfg(windows)]
            ui::activity::sweep_old();
            startup::mark("notify, logic, parity init");
            let locale = ui::system_locale();
            zrzur_i18n::set_locale(locale);
            ui::spellcheck::sync_menu_locale(); // lane select: the text fields' menu
            // the theme saved in the `theme` store, before the first window
            ui::settings::appearance::load_saved_theme(cx);
            ui::apply_theme(locale.is_rtl(), session::load_text_size().unwrap_or(16.), cx);
            startup::mark("locale, spell menu, theme");

            let state = state::new_state(api.clone(), cx);
            startup::mark("app state");
            startup::watch("app state notify", &state, cx);
            let platform_state = state.clone();
            let parity_state = state.clone();
            #[cfg(debug_assertions)]
            devtools::start(state.clone(), cx);
            // below-normal priority while a full-screen game is in front (game_mode.rs)
            game_mode::start(cx);
            // the game overlay and what you play (overlay/mod.rs)
            overlay::init(state.clone(), cx);
            startup::mark("game mode, overlay init");
            let bounds = Bounds::centered(None, size(px(1280.), px(800.)), cx);
            let options = WindowOptions {
                window_bounds: Some(parity::window_place::initial(bounds, cx)),
                // (lane screens) down to a phone's width: the web's phone layout (ui/screens)
                window_min_size: Some(size(px(ui::screens::MIN_WINDOW.0), px(ui::screens::MIN_WINDOW.1))),
                titlebar: Some(TitlebarOptions { title: Some("Zrzur".into()), ..TitleBar::title_bar_options() }),
                // a test run (`ZRZUR_WINDOW_SIZE`) stays behind what the person does
                focus: parity::window_place::forced_size().is_none(),
                ..TitleBar::window_options()
            };
            // (lane overlay) "Zrzur title bar" off: the system's (desktop/mod.rs)
            let options = if desktop::started().custom_frame {
                options
            } else {
                WindowOptions {
                    titlebar: Some(TitlebarOptions { title: Some("Zrzur".into()), appears_transparent: false, traffic_light_position: None }),
                    app_owns_titlebar_drag: false,
                    ..options
                }
            };
            // every window's pictures go to the one bounded cache, also those
            // with no image_cache(...) element around them (list rows, menus,
            // modals, pop-out windows): none go to GPUI's keep-forever store
            image_cache::shared(cx);
            startup::mark("init done, opening the window");
            ui::stream_privacy::early();
            let opened = cx.open_window(options, move |window, cx| {
                redraw::set_main(window.window_handle(), cx);
                // (lane detailA) Windows 11 round corners (overlay/win.rs)
                overlay::win::round_corners(overlay::win::hwnd_of(window));
                let view = cx.new(|cx| ui::ZrzurApp::new(state.clone(), window, cx));
                cx.new(|cx| Root::new(view, window, cx))
            });
            // links, the update check (platform/mod.rs)
            cx.spawn(async move |cx: &mut gpui::AsyncApp| match opened.await {
                Ok(handle) => {
                    let _ = cx.update(|cx| {
                        // (lane overlay) the tray icon, close to the tray (desktop/tray.rs)
                        desktop::tray::start(platform_state.clone(), handle.into(), cx);
                        #[cfg(target_os = "macos")]
                        desktop::mac::start(platform_state.clone(), handle.into(), cx);
                        // (27.0.1 RAM) memory back to Windows while out of sight
                        platform::trim::start(handle.into(), platform_state.clone(), cx);
                        ui::stream_privacy::start(cx);
                        ui::voice_switch::start(handle.into(), platform_state.clone(), cx);
                        parity::start(parity_state, handle.into(), cx);
                        // the call from outside: controllers, taskbar, Touch Bar
                        controls::start(platform_state.clone(), handle.into(), cx);
                        // (lane screens) a monitor unplugged: the window comes back
                        ui::screens::monitors::keep_on_screen(handle.into(), cx);
                        platform::start(platform_state, handle.into(), cx)
                    });
                }
                Err(e) => log::error!("window not opened: {e}"),
            })
            .detach();
            cx.activate(true);
        });
}

//! Zrzur for desktop, native: GPUI on the Zrzur Rust core.
//!
//! Start: `zrzur [--api <url>]` (default `https://api.zrzur.com`, or the
//! `ZRZUR_API` variable; a saved account keeps its own server).

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(debug_assertions)]
mod devtools;
mod errors;
mod runtime;
mod session;
mod state;
mod theme;
mod ui;

use gpui::prelude::*;
use gpui::{App, AppContext, Bounds, TitlebarOptions, WindowBounds, WindowOptions, px, size};
use gpui_component::{Root, TitleBar};

pub const DEFAULT_API: &str = "https://api.zrzur.com";

fn api_from_args() -> String {
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        if a == "--api"
            && let Some(url) = args.next()
        {
            return url;
        }
    }
    std::env::var("ZRZUR_API").unwrap_or_else(|_| DEFAULT_API.to_owned())
}

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn,zrzur=info")).init();
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let handle = runtime::runtime().handle().clone();
    let api = api_from_args();

    gpui_platform::application()
        .with_assets(gpui_kit_assets::AllAssets)
        .with_http_client(runtime::ReqwestHttp::new(handle))
        .run(move |cx: &mut App| {
            gpui_component::init(cx);
            ui::init(cx);
            let locale = ui::system_locale();
            zrzur_i18n::set_locale(locale);
            ui::apply_theme(locale.is_rtl(), cx);

            let state = state::new_state(api.clone(), cx);
            #[cfg(debug_assertions)]
            devtools::start(state.clone(), cx);
            let bounds = Bounds::centered(None, size(px(1280.), px(800.)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(940.), px(560.))),
                titlebar: Some(TitlebarOptions { title: Some("Zrzur".into()), ..TitleBar::title_bar_options() }),
                ..TitleBar::window_options()
            };
            cx.open_window(options, move |window, cx| {
                let view = cx.new(|cx| ui::ZrzurApp::new(state.clone(), window, cx));
                cx.new(|cx| Root::new(view, window, cx))
            })
            .detach_and_log_err(cx);
            cx.activate(true);
        });
}

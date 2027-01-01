//! The design kit lives in `crates/zrzur-ui-kit` (K38 split): every part,
//! the motion engine, the tokens in effect (`tok`), right-to-left text
//! (`dir_text`, `bidi_text`) and the image cache. This module re-exports
//! it whole, so `crate::ui::kit::…` paths stay as they were, and keeps the
//! two parts that draw the app's own screens:
//!
//! - [`dialog`]: the kit's name for `ui::modals::frame`
//! - [`gallery`]: every part in every state (dev command `kit`)
//!
//! [`install_host`] hands the kit what it asks of the app.

pub use zrzur_ui_kit::*;

pub mod dialog;
pub mod gallery;
pub mod remeasure;

/// What the kit asks of the app (`zrzur_ui_kit::host`). Call once, first
/// thing in `main`, before anything draws or reads the Motion store.
pub fn install_host() {
    zrzur_ui_kit::host::set(zrzur_ui_kit::host::Host {
        overlay_open: |cx| {
            crate::ui::menus::is_open(cx)
                || crate::ui::profile::card_is_open(cx)
                || crate::ui::profile::server_card::is_open(cx)
        },
        loading_covering: crate::ui::pages::loading_screen::covering,
        screen_width: crate::ui::screens::width,
        motion_store: || crate::logic::stores().lock().motion.clone(),
        motion_save: |f| {
            crate::logic::stores()
                .lock()
                .update("motion", |st| f(&mut st.motion))
        },
        count: crate::startup::count,
        dev: gallery::motion_dev,
    });
}

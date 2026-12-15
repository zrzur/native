//! The app side of `zrzur-logic`: the web's `State` (`components/state/
//! index.tsx`) holding every store, saved in `<data dir>/state/<key>.json`,
//! with the web's write delay and the settings sync to the server
//! (`SyncWorker.tsx`). Plus the keyboard shortcuts as GPUI key bindings
//! ([`keys`]) and the interface sounds ([`sounds`]).
//!
//! Views read stores with `logic::stores().lock().settings...` and change
//! them through [`Stores::update`], which queues the disk write and, for a
//! synced store, the upload. The stores and the sync live in the core
//! (`zrzur_core::stores`, `zrzur_core::session::AppCore`).

pub mod keys;
pub mod notifications;
pub mod sounds;

use parking_lot::Mutex;

/// The stores moved into the core (lane core, step 7): `zrzur_core::stores`,
/// with the data folder from `platform/services.rs` and the device's
/// languages from here. The settings sync runs in `AppCore` while signed in.
pub use zrzur_core::stores::Stores;

/// The app's stores (one set per computer, like the web's per browser;
/// `accountSettings` swaps the synced part when switching accounts).
pub fn stores() -> &'static Mutex<Stores> {
    zrzur_core::stores::global_or_init(&crate::platform::services::DesktopPaths, || sys_locale::get_locales().collect())
}

/// Starts the disk writer (every 300 ms it writes the stores whose delay is
/// over) and the settings sync. Call once at startup.
pub fn init(cx: &mut gpui::App) {
    let _ = stores();
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(std::time::Duration::from_millis(300)).await;
            stores().lock().flush_due();
        }
    })
    .detach();
    cx.on_app_quit(|_| {
        stores().lock().flush_all();
        async {}
    })
    .detach();
    keys::init(cx);
}

/// `SyncWorker`, REMOTE->LOCAL on connect: fetch every synced key.
pub async fn initial_sync(api: &zrzur_core::Api) {
    zrzur_core::stores::initial_sync(stores(), api).await;
}

/// `SyncWorker`, LOCAL->REMOTE: send what waits, if anything.
pub async fn sync_out(api: &zrzur_core::Api) {
    zrzur_core::stores::sync_out(stores(), api).await;
}

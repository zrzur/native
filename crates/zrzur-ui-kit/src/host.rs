//! What the kit asks of the app (K38 split). The kit is drawn by the app
//! but must not reach into its screens, so the few things it needs to know
//! (is a menu open, how wide is the window, the saved Motion store) are
//! plain functions the app hands over once at start-up with [`set`].
//! Before that (and in the kit's own tests) the neutral answers below hold.

use std::sync::OnceLock;

use gpui::App;
use zrzur_logic::state::motion::Motion;
use zrzur_logic::state::store::StoreKind as _;

/// The app's answers. Every field is a plain function, so the kit holds no
/// app state of its own.
pub struct Host {
    /// A context menu or a profile card is up (tooltips stay hidden).
    pub overlay_open: fn(&App) -> bool,
    /// The loading screen still covers the window (snackbars wait).
    pub loading_covering: fn() -> bool,
    /// The window's width in px (navigation hides below 900).
    pub screen_width: fn() -> f32,
    /// The saved `motion` store.
    pub motion_store: fn() -> Motion,
    /// Change and save the `motion` store.
    pub motion_save: fn(&mut dyn FnMut(&mut Motion)),
    /// Count an event for the render log (`ZRZUR_PERF_RENDERS`).
    pub count: fn(&'static str),
    /// Dev commands `kit-motion-…` that play the app's own parts; false when
    /// the command is not one of them.
    pub dev: fn(&str, &mut App) -> bool,
}

static HOST: OnceLock<Host> = OnceLock::new();

static DETACHED: Host = Host {
    overlay_open: |_| false,
    loading_covering: || false,
    screen_width: || 1280.,
    motion_store: Motion::default_value,
    motion_save: |_| {},
    count: |_| {},
    dev: |_, _| false,
};

/// Hand the app's answers to the kit (once, before the first window).
pub fn set(host: Host) {
    let _ = HOST.set(host);
}

fn get() -> &'static Host {
    HOST.get().unwrap_or(&DETACHED)
}

pub fn overlay_open(cx: &App) -> bool {
    (get().overlay_open)(cx)
}

pub fn loading_covering() -> bool {
    (get().loading_covering)()
}

pub fn screen_width() -> f32 {
    (get().screen_width)()
}

pub fn motion_store() -> Motion {
    (get().motion_store)()
}

pub fn motion_save(f: &mut dyn FnMut(&mut Motion)) {
    (get().motion_save)(f)
}

pub fn count(what: &'static str) {
    (get().count)(what)
}

pub fn dev(cmd: &str, cx: &mut App) -> bool {
    (get().dev)(cmd, cx)
}

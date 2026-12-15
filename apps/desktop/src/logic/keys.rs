//! `components/keybinds/**` in GPUI: every changeable shortcut of the web
//! keymap (defaults per platform, plus the person's own keys from the
//! `keybinds` store) is a [`Shortcut`] action bound at startup and again
//! after a change ([`rebind`]). Views handle it with
//! `.on_action(cx.listener(|this, a: &Shortcut, window, cx| match a.id() { ... }))`.
//!
//! The context actions (Escape order, "start typing") follow
//! `zrzur_logic::keybinds::keybind_handler`; the settings page lists
//! [`groups`].

use gpui::{App, KeyBinding};
use serde::Deserialize;
use zrzur_logic::keybinds::gpui_keys::combo_to_gpui;
use zrzur_logic::keybinds::keymap::{Keymap, Platform, ShortcutId};
use zrzur_logic::keybinds::keymap_compile::table_for;
use zrzur_logic::keybinds::settings_list::{self, Group, ListOptions};

/// One of the web's changeable shortcuts (`ShortcutId`, web id in `id`).
#[derive(Clone, PartialEq, Deserialize, gpui::Action)]
#[action(namespace = zrzur, no_json)]
pub struct Shortcut {
    pub id: String,
}

impl Shortcut {
    pub fn id(&self) -> Option<ShortcutId> {
        ShortcutId::from_str(&self.id)
    }
}

/// The keymap in force: the person's keys over the platform defaults.
pub fn keymap() -> Keymap {
    table_for(&super::stores().lock().keybinds, Platform::current())
}

/// The GPUI bindings for a keymap (keys GPUI cannot name are left out).
pub fn bindings(map: &Keymap) -> Vec<KeyBinding> {
    let sys = Platform::current();
    ShortcutId::ALL
        .iter()
        .filter_map(|id| {
            let keys = combo_to_gpui(map.combo(*id), sys)?;
            Some(KeyBinding::new(
                leak(keys),
                Shortcut {
                    id: id.as_str().to_owned(),
                },
                None,
            ))
        })
        .collect()
}

/// `KeyBinding::new` wants `&'static str`; the set of shortcut strings is
/// small and only grows when the person rebinds a key.
fn leak(keys: String) -> &'static str {
    static SEEN: parking_lot::Mutex<Vec<&'static str>> = parking_lot::Mutex::new(Vec::new());
    let mut seen = SEEN.lock();
    if let Some(k) = seen.iter().find(|k| **k == keys) {
        return k;
    }
    let k: &'static str = Box::leak(keys.into_boxed_str());
    seen.push(k);
    k
}

/// The keys bound now (to turn off after a change).
static BOUND: parking_lot::Mutex<Vec<String>> = parking_lot::Mutex::new(Vec::new());

pub fn init(cx: &mut App) {
    let map = keymap();
    let sys = Platform::current();
    *BOUND.lock() = ShortcutId::ALL
        .iter()
        .filter_map(|id| combo_to_gpui(map.combo(*id), sys))
        .collect();
    cx.bind_keys(bindings(&map));
}

/// After the person changes a shortcut (or one syncs in): bind the new
/// keys, and turn the keys no longer used off (`NoAction`); GPUI keeps
/// earlier bindings and the latest wins.
pub fn rebind(cx: &mut App) {
    let map = keymap();
    let sys = Platform::current();
    let now: Vec<String> = ShortcutId::ALL
        .iter()
        .filter_map(|id| combo_to_gpui(map.combo(*id), sys))
        .collect();
    let mut bound = BOUND.lock();
    let off: Vec<KeyBinding> = bound
        .iter()
        .filter(|k| !now.contains(k))
        .map(|k| KeyBinding::new(leak(k.clone()), gpui::NoAction, None))
        .collect();
    cx.bind_keys(off);
    cx.bind_keys(bindings(&map));
    *bound = now;
}

/// The shortcuts page's groups and rows (titles are msgids).
pub fn groups(saved_reminders: bool) -> Vec<Group> {
    settings_list::groups(&ListOptions {
        desktop_app: true,
        saved_reminders,
        ..Default::default()
    })
}

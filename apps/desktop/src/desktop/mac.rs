//! What a Mac app has where Windows has the tray: the menu bar with its
//! keys (Command+Q, H, M, W, the comma), Mute and Deafen in the Dock icon's
//! menu, and closing the window, which hides Zrzur while calls and
//! notifications go on; a click on the Dock icon brings it back.
//! Type-checked only: not yet run on a Mac.

use gpui::{AnyWindowHandle, App, Entity, KeyBinding, Menu, MenuItem, OsAction, SystemMenuType};
use gpui_component::input::{Copy, Cut, Paste, Redo, SelectAll, Undo};
use zrzur_i18n::t;

use crate::parity::{GoBack, GoForward, ZoomIn, ZoomOut, ZoomReset};
use crate::state::{AppState, SettingsTarget, StateEvent};

gpui::actions!(
    zrzur_mac,
    [
        Quit,
        Hide,
        HideOthers,
        ShowAll,
        Preferences,
        Minimise,
        CloseWindow,
        Mute,
        Deafen
    ]
);

/// Before the first window: the keys the menus show
pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("cmd-q", Quit, None),
        KeyBinding::new("cmd-h", Hide, None),
        KeyBinding::new("cmd-alt-h", HideOthers, None),
        KeyBinding::new("cmd-,", Preferences, None),
        KeyBinding::new("cmd-m", Minimise, None),
        KeyBinding::new("cmd-w", CloseWindow, None),
    ]);
    cx.on_action(|_: &Quit, cx| cx.quit());
    cx.on_action(|_: &Hide, cx| cx.hide());
    cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
    cx.on_action(|_: &ShowAll, cx| cx.unhide_other_apps());
    // after the window's own turn: the key arrives while it is being updated
    cx.on_action(|_: &Minimise, cx| {
        cx.defer(|cx| {
            if let Some(w) = cx.active_window() {
                let _ = w.update(cx, |_, w, _| w.minimize_window());
            }
        })
    });
    cx.on_action(|_: &CloseWindow, cx| {
        cx.defer(|cx| {
            if let Some(w) = cx.active_window() {
                let _ = w.update(cx, |_, w, cx| crate::ui::frame::close(w, cx));
            }
        })
    });
}

/// After the main window opened
pub fn start(state: Entity<AppState>, window: AnyWindowHandle, cx: &mut App) {
    let _ = window.update(cx, |_, w, cx| {
        crate::ui::frame::on_close(w, cx, |_, cx| {
            cx.hide();
            false
        });
    });
    let st = state.clone();
    cx.on_action(move |_: &Preferences, cx| {
        let st = st.clone();
        cx.defer(move |cx| {
            crate::desktop::tray::show(window, cx);
            st.update(cx, |s, cx| {
                if s.store.me().is_some() {
                    s.open_settings(SettingsTarget::User("account".into()), cx);
                }
            });
        })
    });
    let st = state.clone();
    cx.on_action(move |_: &Mute, cx| crate::voice::toggle_mute(&st, cx));
    let st = state.clone();
    cx.on_action(move |_: &Deafen, cx| crate::voice::toggle_deafen(&st, cx));
    menus(cx);
    cx.subscribe(&state, |_, event, cx| {
        if matches!(event, StateEvent::LanguageChanged) {
            menus(cx);
        }
    })
    .detach();
}

/// The Dock icon, clicked with no window to see (the hidden app the system
/// shows by itself)
pub fn reopen(cx: &mut App) {
    cx.activate(true);
    if let Some(w) = crate::redraw::main_handle(cx) {
        let _ = w.update(cx, |_, w, _| w.activate_window());
    }
}

fn menus(cx: &mut App) {
    let bar = [
        // the system writes the app's own name over this one
        Menu::new("Zrzur").items([
            MenuItem::action(t("Settings"), Preferences),
            MenuItem::separator(),
            MenuItem::os_submenu("Services", SystemMenuType::Services),
            MenuItem::separator(),
            MenuItem::action(t("Hide Zrzur"), Hide),
            MenuItem::action(t("Hide others"), HideOthers),
            MenuItem::action(t("Show all"), ShowAll),
            MenuItem::separator(),
            MenuItem::action(t("Quit Zrzur"), Quit),
        ]),
        Menu::new(t("Edit")).items([
            MenuItem::os_action(t("Undo"), Undo, OsAction::Undo),
            MenuItem::os_action(t("Redo"), Redo, OsAction::Redo),
            MenuItem::separator(),
            MenuItem::os_action(t("Cut"), Cut, OsAction::Cut),
            MenuItem::os_action(t("Copy"), Copy, OsAction::Copy),
            MenuItem::os_action(t("Paste"), Paste, OsAction::Paste),
            MenuItem::os_action(t("Select all"), SelectAll, OsAction::SelectAll),
        ]),
        Menu::new(t("View")).items([
            MenuItem::action(t("Back"), GoBack),
            MenuItem::action(t("Forward"), GoForward),
            MenuItem::separator(),
            MenuItem::action(t("Zoom in"), ZoomIn),
            MenuItem::action(t("Zoom out"), ZoomOut),
            MenuItem::action(t("Actual size"), ZoomReset),
        ]),
        Menu::new(t("Window")).items([
            MenuItem::action(t("Minimise"), Minimise),
            MenuItem::action(t("Close"), CloseWindow),
        ]),
    ];
    cx.set_menus(bar);
    cx.set_dock_menu(vec![
        MenuItem::action(t("Mute"), Mute),
        MenuItem::action(t("Deafen"), Deafen),
    ]);
}

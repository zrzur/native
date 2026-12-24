//! (lane screens) Every window size, from a phone-sized window (360 × 500)
//! to a 5120 px ultrawide or a monitor turned on its side.
//!
//! - The web's breakpoints (`components/common/Breakpoint.ts`): phone is
//!   `(max-width: 600px)`, tablet `(max-width: 840px), (max-height: 600px)`,
//!   desktop the rest (`Device.tsx` `layout()`).
//! - Phones: the page and the menu (server rail + channel list) are one
//!   screen each, the page sliding over the menu (`SlideDrawer.ts`). At the
//!   lists' own address (Home) the menu stays (Interface.tsx: phones have no
//!   Home page). Picking a channel or a conversation shows its page; another
//!   server keeps the menu up so a channel can be picked.
//! - The header's sidebar toggle (`CommonHeader.tsx` `HeaderIcon`): the
//!   back arrow to the menu on phones, else the main sidebar
//!   (`LAYOUT_SECTIONS.PRIMARY_SIDEBAR`) in and out.
//! - Below the desktop layout the member list and the side panels lie over
//!   the conversation instead of squeezing it (TextChannel.tsx
//!   `overlaySidebar`); on phones they take the whole width.
//! - Development: `win-size <w> <h>`, `win-pos <x> <y>`, `win-info`,
//!   `drawer menu|page`, `win-sidebar`, `win-members`.
//!
//! Nothing here is drawn per size: the shell reads [`layout`] once per
//! frame and leaves out what a size does not show (no second copy of any
//! view, so no memory is spent on sizes).

pub mod call_bar;
pub mod monitors;
pub mod unique;
pub mod windows;

use std::cell::{Cell, RefCell};

use gpui::{App, Window, px, size};

/// `Device.layout()`
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Layout {
    Phone,
    Tablet,
    Desktop,
}

/// The smallest window: a phone held upright (360 wide) and a short
/// landscape laptop window (500 high). The Tauri app stopped at 940 × 500
/// because it had no phone layout; the web has one, so the native app
/// follows the web down to a phone's width.
pub const MIN_WINDOW: (f32, f32) = (360., 500.);

/// `Breakpoint.phone` / `Breakpoint.tablet`
pub fn layout_for(w: f32, h: f32) -> Layout {
    if w <= 600. {
        Layout::Phone
    } else if w <= 840. || h <= 600. {
        Layout::Tablet
    } else {
        Layout::Desktop
    }
}

thread_local! {
    static LAYOUT: Cell<Layout> = const { Cell::new(Layout::Desktop) };
    /// phones: the menu is shown (the page slid aside)
    static MENU: Cell<bool> = const { Cell::new(false) };
    /// the development command `win-size` set the size
    static DEV_SIZED: Cell<bool> = const { Cell::new(false) };
    /// the main window's width
    static WIDTH: Cell<f32> = const { Cell::new(1280.) };
    /// phones: a server was just picked on the rail
    static PICKED: Cell<bool> = const { Cell::new(false) };
    /// desktop and tablet: the channel list folded away by the header's toggle
    static SIDEBAR_HIDDEN: Cell<bool> = const { Cell::new(false) };
    /// below the desktop layout: the member list opened over the conversation
    static MEMBERS: Cell<bool> = const { Cell::new(false) };
    /// phones: a settings page is open over the settings list
    static SETTINGS_PAGE: Cell<bool> = const { Cell::new(false) };
    /// the place last drawn: (server or "home", page)
    static PLACE: RefCell<(String, String)> = const { RefCell::new((String::new(), String::new())) };
}

/// The window's size, read once per frame by the shell.
/// [`set_window`] from any view drawn in the main window (settings and the
/// full pages draw before or without the shell): the layout follows a
/// resize at once. Other windows (pop-outs) leave it alone.
pub fn follow_window(window: &Window, cx: &gpui::App) {
    if crate::redraw::main_handle(cx).is_none_or(|h| h.window_id() == window.window_handle().window_id()) {
        set_window(window);
    }
}

pub fn set_window(window: &Window) {
    let s = window.viewport_size();
    WIDTH.with(|w| w.set(f32::from(s.width)));
    let next = layout_for(f32::from(s.width), f32::from(s.height));
    let was = LAYOUT.with(|l| l.replace(next));
    if was != next {
        // the page and the menu side by side again
        if next != Layout::Phone {
            MENU.with(|m| m.set(false));
        }
        // the member overlay belongs to the narrow layouts
        if next == Layout::Desktop {
            MEMBERS.with(|m| m.set(false));
        }
    }
}

/// `win-size` was used: the window's place is not kept
pub fn dev_sized() -> bool {
    DEV_SIZED.with(Cell::get)
}

/// The main window's width, as last drawn (the web's `100vw` queries)
pub fn width() -> f32 {
    WIDTH.with(Cell::get)
}

pub fn layout() -> Layout {
    LAYOUT.with(Cell::get)
}

pub fn phone() -> bool {
    layout() == Layout::Phone
}

pub fn desktop() -> bool {
    layout() == Layout::Desktop
}

/// The shell tells where it is: a new page in the same server (a channel
/// or a conversation picked in the list) shows the page on a phone; a new
/// server keeps the menu up. A new page closes the member overlay.
pub fn follow_place(server: &str, page: &str) {
    PLACE.with(|p| {
        let mut p = p.borrow_mut();
        if p.1 != page {
            // a server picked on the rail shows its channel list
            // (`server_picked`); any other new page shows the page
            let picked = PICKED.with(|k| k.replace(false));
            MENU.with(|m| m.set(picked && p.0 != server));
            MEMBERS.with(|m| m.set(false));
        }
        if p.0 != server || p.1 != page {
            *p = (server.to_owned(), page.to_owned());
        }
    });
}

/// `AppState::open_server` (the rail): on a phone the next page waits
/// behind the server's channel list, as the web's drawer does.
pub fn server_picked() {
    PICKED.with(|k| k.set(true));
}

/// Phones: the menu is on screen instead of the page (always at Home).
pub fn menu_shown(home: bool) -> bool {
    phone() && (home || MENU.with(Cell::get))
}

/// The channel list beside the rail (not on phones, where the menu is a
/// screen of its own)
pub fn sidebar_shown() -> bool {
    !SIDEBAR_HIDDEN.with(Cell::get)
}

/// The header's toggle: the menu on a phone, else the channel list in or out.
pub fn toggle_sidebar(cx: &mut App) {
    // (lane tall) the tall layout has no list beside the page: the button
    // opens its server and channel lists over the page instead
    if crate::ui::screen_parts::on() {
        crate::ui::screen_parts::tower::toggle_list(cx);
        return;
    }
    if phone() {
        MENU.with(|m| m.set(true));
    } else {
        SIDEBAR_HIDDEN.with(|h| h.set(!h.get()));
    }
    crate::redraw::main(cx);
}

/// Phones: back to the page (the menu slid away).
pub fn show_page(cx: &mut App) {
    MENU.with(|m| m.set(false));
    crate::redraw::main(cx);
}

/// Phones: settings show their list (`SettingsSidebar` at 100vw) or one
/// page with a way back to the list, never both squeezed side by side.
pub fn settings_list_shown() -> bool {
    phone() && !SETTINGS_PAGE.with(Cell::get)
}

/// What settings start with in a narrow window: a page or their list.
/// The caller draws (`AppState::open_settings`).
pub fn settings_start(page: bool) {
    SETTINGS_PAGE.with(|s| s.set(page));
}

/// A settings entry was picked (`true`) or the page's back arrow (`false`).
pub fn settings_page(open: bool, cx: &mut App) {
    SETTINGS_PAGE.with(|s| s.set(open));
    crate::redraw::main(cx);
}

/// A dialog's width: `want`, at most the window less 16 px on each side
/// (Dialog.tsx `maxWidth: calc(100vw - 32px)`; phones: the whole width).
pub fn dialog_width(want: f32, window: &Window) -> f32 {
    let vw = f32::from(window.viewport_size().width);
    if vw <= 600. { want.min(vw) } else { want.min(vw - 32.) }.max(200.)
}

/// Below the desktop layout: is the member list open over the conversation?
pub fn members_overlay() -> bool {
    MEMBERS.with(Cell::get)
}

pub fn toggle_members(cx: &mut App) {
    MEMBERS.with(|m| m.set(!m.get()));
    crate::redraw::main(cx);
}

/// Side panels and the member list lie over the conversation (not beside
/// it) below the desktop layout, or when the conversation itself is narrow
/// (split view, a part): `width` is the conversation's own, 0 if not known.
pub fn overlay_panels(width: f32) -> bool {
    !desktop() || (width > 0. && width < 720.)
}

/// `win-size <w> <h>` (logical px), `win-pos <x> <y>` (screen px),
/// `win-info`, `drawer menu|page`, `win-sidebar`, `win-members`,
/// (`win-window <path>`, a place in a window of its own, is in devtools.rs).
pub fn dev(cmd: &str, rest: &str, cx: &mut App) {
    let mut it = rest.split_whitespace().map(|n| n.parse::<f32>().unwrap_or(0.));
    let (a, b) = (it.next().unwrap_or(0.), it.next().unwrap_or(0.));
    let Some(main) = crate::redraw::main_handle(cx) else { return };
    match cmd {
        "win-size" if a > 0. && b > 0. => {
            // a test's size is not kept for the next start (window_place)
            DEV_SIZED.with(|d| d.set(true));
            let _ = main.update(cx, |_, window, _| {
                // larger than this machine's screen: allowed in development
                #[cfg(all(windows, debug_assertions))]
                monitors::allow_any_size(crate::overlay::win::hwnd_of(window));
                window.resize(size(px(a), px(b)))
            });
        }
        "win-pos" => {
            let hwnd = main.update(cx, |_, window, _| crate::overlay::win::hwnd_of(window)).unwrap_or(0);
            monitors::move_to(hwnd, a as i32, b as i32);
        }
        "win-info" => {
            let _ = main.update(cx, |_, window, cx| {
                let v = window.viewport_size();
                let screens: Vec<String> = cx
                    .displays()
                    .iter()
                    .map(|d| {
                        let b = d.bounds();
                        format!("{}x{}@{},{}", f32::from(b.size.width), f32::from(b.size.height), f32::from(b.origin.x), f32::from(b.origin.y))
                    })
                    .collect();
                log::warn!(
                    "dev win-info: viewport {}x{} scale {} layout {:?} bounds {:?} screens {:?}",
                    f32::from(v.width),
                    f32::from(v.height),
                    window.scale_factor(),
                    layout(),
                    window.bounds(),
                    screens
                );
            });
        }
        "drawer" => {
            MENU.with(|m| m.set(rest.trim() == "menu"));
            crate::redraw::main(cx);
        }
        "win-sidebar" => toggle_sidebar(cx),
        "win-members" => toggle_members(cx),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_webs_breakpoints() {
        assert_eq!(layout_for(360., 640.), Layout::Phone);
        assert_eq!(layout_for(600., 900.), Layout::Phone);
        assert_eq!(layout_for(601., 900.), Layout::Tablet);
        assert_eq!(layout_for(768., 1024.), Layout::Tablet);
        assert_eq!(layout_for(1280., 600.), Layout::Tablet);
        assert_eq!(layout_for(1280., 720.), Layout::Desktop);
        assert_eq!(layout_for(1080., 1920.), Layout::Desktop);
        assert_eq!(layout_for(5120., 1440.), Layout::Desktop);
    }

    #[test]
    fn picking_a_channel_shows_its_page() {
        MENU.with(|m| m.set(true));
        follow_place("s1", "c1");
        assert!(!MENU.with(Cell::get));
        // another server picked on the rail: the menu stays to pick a channel
        server_picked();
        follow_place("s2", "c9");
        assert!(MENU.with(Cell::get));
        // a channel in the same server: its page
        follow_place("s2", "c10");
        assert!(!MENU.with(Cell::get));
        // the server already open picked again, then a channel: its page
        server_picked();
        follow_place("s2", "c11");
        assert!(!MENU.with(Cell::get));
        // a link straight into another server's channel: its page
        follow_place("s3", "c1");
        assert!(!MENU.with(Cell::get));
    }
}

//! (lane setx) The web's unsaved-changes guard (`Settings.tsx` `holdBack`,
//! `UnsavedChanges.tsx`, `SettingsSaveBar`'s nudge): while a save bar on the
//! open page has changes (or is saving), picking another page in the
//! sidebar or the tabs, the account card, the close button and Escape are
//! held back; each time the round goes up, and the bar shakes once
//! (`zNudge`), gets the warning edge and says "Save or reset your changes
//! first." for 2.4 s.
//!
//! Save bars report each frame with [`report`] (the web's `register`);
//! the settings frame asks [`hold_back`] before it leaves. Moves made by a
//! page itself (after a save, a delete) are not held back.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::time::{Duration, Instant};

use gpui::{AnyElement, App, IntoElement, ParentElement, Styled, div, px};
use gpui_component::Icon;
use gpui_kit_assets::IconName as L;
use zrzur_i18n::t;

use super::parts::hrow;
use zrzur_design::Palette;

/// `nudge` lasts this long (`setTimeout(.., 2400)`).
const NUDGE: Duration = Duration::from_millis(2400);

thread_local! {
    static DIRTY: RefCell<HashMap<String, bool>> = RefCell::new(HashMap::new());
    static ROUND: Cell<u64> = const { Cell::new(0) };
    static UNTIL: Cell<Option<Instant>> = const { Cell::new(None) };
    static PAGE: RefCell<String> = const { RefCell::new(String::new()) };
}

/// A save bar says whether it has unsaved changes (`show || saving`).
pub fn report(id: &str, dirty: bool) {
    DIRTY.with(|m| {
        let mut m = m.borrow_mut();
        if m.get(id) != Some(&dirty) {
            m.insert(id.to_owned(), dirty);
        }
    });
}

/// The settings frame shows `page`: bars of other pages no longer count.
pub fn on_page(page: &str) {
    let changed = PAGE.with(|p| {
        let mut p = p.borrow_mut();
        (*p != page).then(|| *p = page.to_owned()).is_some()
    });
    if changed {
        DIRTY.with(|m| m.borrow_mut().clear());
        UNTIL.with(|u| u.set(None));
    }
}

/// `holdBack`: true (and the bar nudges) while something is unsaved.
pub fn hold_back(cx: &mut App) -> bool {
    if !DIRTY.with(|m| m.borrow().values().any(|d| *d)) {
        return false;
    }
    ROUND.with(|r| r.set(r.get() + 1));
    UNTIL.with(|u| u.set(Some(Instant::now() + NUDGE)));
    cx.refresh_windows();
    cx.spawn(async move |cx| {
        cx.background_executor()
            .timer(NUDGE + Duration::from_millis(20))
            .await;
        cx.update(|cx| cx.refresh_windows());
    })
    .detach();
    true
}

/// How many times leaving was held back (`attention`).
pub fn round() -> u64 {
    ROUND.with(|r| r.get())
}

/// Whether the bars show the nudge now.
pub fn nudging() -> bool {
    UNTIL.with(|u| u.get()).is_some_and(|t| Instant::now() < t)
}

/// `BarText[data-attention]`: the warning icon and "Save or reset your
/// changes first." in the warning colour, while nudging.
pub fn nudge_text(p: &Palette) -> Option<AnyElement> {
    nudging().then(|| {
        hrow()
            .gap(px(8.))
            .items_center()
            .text_color(p.warning)
            .child(
                Icon::new(L::CircleAlert)
                    .size(px(18.))
                    .text_color(p.warning),
            )
            .child(
                div()
                    .min_w_0()
                    .child(t("Save or reset your changes first.").into_owned()),
            )
            .into_any_element()
    })
}

/// `Bar[data-attention]`: the warning edge while nudging, and the shake
/// each round.
pub fn bar(p: &Palette, bar: gpui::Div, id: &str) -> AnyElement {
    // only while nudging: a bar that shows up later does not shake
    if !nudging() {
        return bar.into_any_element();
    }
    zrzur_ui_kit::presence::nudge(bar.border_color(p.warning), id, round())
}

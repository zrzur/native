//! The "Game overlay" section of Settings → Desktop, ported from the web's
//! `settings/user/Native.tsx` (shown where the app has an overlay: Windows).
//! The values are the overlay's own (`overlay.json`), as the web reads them
//! from the desktop app (`overlay.state()`).

#[allow(unused_imports)]
use crate::ui::kit::select::{SelectItem, SelectMenu}; // (lane controls) the app's one select
use gpui::{StatefulInteractiveElement as _, AnyElement, App, AppContext, Context, Entity, Global, IntoElement, ParentElement, Render, Styled, Window, div, px};
use gpui_kit_assets::IconName as L;
use zrzur_i18n::t;

use super::config::OverlayConfig;
use crate::ui::colors;
use crate::ui::settings::parts::{self, Variant, row, section, toggle};

pub struct OverlayRows {
    _sub: Option<gpui::Subscription>,
}

struct RowsGlobal(Entity<OverlayRows>);
impl Global for RowsGlobal {}

/// The section as a view of its own (redrawn when the overlay's settings
/// change); `None` where the app has no overlay
pub fn view(cx: &mut App) -> Option<Entity<OverlayRows>> {
    if !cfg!(windows) {
        return None;
    }
    let overlay = super::get(cx)?;
    if let Some(g) = cx.try_global::<RowsGlobal>() {
        return Some(g.0.clone());
    }
    let e = cx.new(|cx: &mut Context<OverlayRows>| OverlayRows { _sub: Some(cx.observe(&overlay, |_, _, cx| cx.notify())) });
    cx.set_global(RowsGlobal(e.clone()));
    Some(e)
}

fn change(f: impl FnOnce(&mut OverlayConfig) + 'static) -> impl Fn(&mut Window, &mut App) + 'static {
    let f = std::cell::RefCell::new(Some(f));
    move |_, cx| {
        let Some(f) = f.borrow_mut().take() else { return };
        if let Some(o) = super::get(cx) {
            o.update(cx, |o, cx| o.change(f, cx));
        }
    }
}

fn set(f: fn(&mut OverlayConfig, bool)) -> impl Fn(bool, &mut Window, &mut App) + 'static {
    move |on, _, cx| {
        if let Some(o) = super::get(cx) {
            o.update(cx, |o, cx| o.change(|c| f(c, on), cx));
        }
    }
}

impl Render for OverlayRows {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let Some(o) = super::get(cx) else { return div().into_any_element() };
        let c = o.read(cx).config.clone();
        // a switch row: the whole row and its switch flip the value
        let switch = |id: &'static str, icon: L, title: String, desc: Option<String>, on: bool, f: fn(&mut OverlayConfig, bool)| {
            let mut r = row(id, title).icon(icon).on_click(move |w, cx| set(f)(!on, w, cx)).control(toggle(&p, gpui::SharedString::from(format!("{id}-t")), on, set(f)));
            if let Some(d) = desc {
                r = r.description(d);
            }
            r
        };
        let mut s = section(t("Game overlay"))
            .description(t("Who is in your call and new messages over your game. Press its key in a game for the call's controls and a chat."))
            .row(switch(
                "ov-on",
                L::Gamepad2,
                t("Show the overlay over games").into_owned(),
                Some(t("Names and pictures of the people in your call, with a ring around whoever speaks.").into_owned()),
                c.overlay,
                |c, on| c.overlay = on,
            ));
        if c.overlay {
            let key_menu = parts::select(&p, "ov-key-s", super::win::key_label(&c.overlay_key), 200., |menu, _, _| {
                let mut menu = menu;
                for (value, label) in super::win::KEYS {
                    menu = menu.item(SelectItem::new(label).on_click(move |_, w, cx| change(move |c| c.overlay_key = value.into())(w, cx)));
                }
                menu
            });
            s = s.row(
                row("ov-key", t("Key to open it"))
                    .icon(L::Keyboard)
                    .description(t("Press it in a game for the call's controls and a chat. Esc or the key again goes back to the game."))
                    .control(key_menu),
            );
            s = s.row(switch(
                "ov-notes",
                L::Bell,
                t("New messages over the game").into_owned(),
                Some(t("Direct messages and mentions show for a few seconds. Open the overlay and click one to answer.").into_owned()),
                c.overlay_notifications,
                |c, on| c.overlay_notifications = on,
            ));
            if c.overlay_notifications {
                s = s.row(switch(
                    "ov-beside",
                    L::Monitor,
                    t("Not while Zrzur is on another screen").into_owned(),
                    Some(t("With Zrzur open on a second screen beside the game, messages show there only, not over the game as well.").into_owned()),
                    c.overlay_quiet_beside,
                    |c, on| c.overlay_quiet_beside = on,
                ));
            }
            s = s.row(switch(
                "ov-always",
                L::AppWindow,
                t("Also over other apps").into_owned(),
                Some(t("Shows over every app in front, not only games.").into_owned()),
                c.overlay_always,
                |c, on| c.overlay_always = on,
            ));
            s = s.row(switch(
                "ov-speaking",
                L::AudioWaveform,
                t("Only who is speaking").into_owned(),
                Some(t("Lists a person only while they talk.").into_owned()),
                c.overlay_speaking_only,
                |c, on| c.overlay_speaking_only = on,
            ));
            let names = [t("Always").into_owned(), t("While speaking").into_owned(), t("Never").into_owned()];
            let names_label = names[c.overlay_names.min(2) as usize].clone();
            let names_menu = parts::select(&p, "ov-names-s", names_label, 200., move |menu, _, _| {
                let mut menu = menu;
                for (i, label) in names.iter().enumerate() {
                    menu = menu.item(SelectItem::new(label.clone()).on_click(move |_, w, cx| change(move |c| c.overlay_names = i as u8)(w, cx)));
                }
                menu
            });
            s = s.row(row("ov-names", t("Names")).icon(L::CircleUser).control(names_menu));
            s = s.row(switch(
                "ov-big",
                L::Image,
                t("Large pictures").into_owned(),
                Some(t("Bigger pictures in the voice box.").into_owned()),
                c.overlay_big_avatars,
                |c, on| c.overlay_big_avatars = on,
            ));
            let corners = [t("Top left").into_owned(), t("Top right").into_owned(), t("Bottom left").into_owned(), t("Bottom right").into_owned()];
            let corner_label = corners[c.overlay_corner.min(3) as usize].clone();
            let corner_menu = parts::select(&p, "ov-corner-s", corner_label, 200., move |menu, _, _| {
                let mut menu = menu;
                for (i, label) in corners.iter().enumerate() {
                    menu = menu.item(SelectItem::new(label.clone()).on_click(move |_, w, cx| {
                        change(move |c| {
                            c.overlay_corner = i as u8;
                            // the voice and notifications widgets go back there
                            c.moved_back(&["voice", "notifications"]);
                        })(w, cx)
                    }));
                }
                menu
            });
            s = s.row(
                row("ov-corner", t("Corner"))
                    .icon(L::LayoutGrid)
                    .description(t("Where the voice box starts. Open the overlay to drag it anywhere."))
                    .control(corner_menu),
            );
            let try_it = parts::button(&p, "ov-try-b", t("Show"), Variant::Tonal).on_click(|_, _, cx| {
                if let Some(o) = super::get(cx) {
                    o.update(cx, |o, cx| o.preview(cx));
                }
            });
            s = s.row(
                row("ov-try", t("Try it"))
                    .icon(L::Eye)
                    .description(t("Shows sample people in that corner for ten seconds."))
                    .control(try_it),
            );
        }
        div().w_full().mt(px(0.)).child(s.render(&p)).into_any_element()
    }
}

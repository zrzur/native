//! Settings → Game overlay (Windows, where the app has one): the game that
//! runs now with its own switch, the overlay's switch and key, the voice
//! list with a sample of how it looks, messages, and the games without it.
//! Its first switches come from the web's `settings/user/Native.tsx`.
//! The values are the overlay's own (`overlay.json`), as the web reads them
//! from the desktop app (`overlay.state()`).

#[allow(unused_imports)]
use crate::ui::kit::select::{SelectItem, SelectMenu}; // (lane controls) the app's one select
use gpui::prelude::FluentBuilder as _;
use gpui::{
    App, AppContext, Context, Entity, Global, IntoElement, ParentElement, Render,
    StatefulInteractiveElement as _, Styled, Window, div, px,
};
use gpui_kit_assets::IconName as L;
use zrzur_i18n::t;

use super::config::OverlayConfig;
use crate::ui::colors;
use crate::ui::settings::parts::{self, Variant, row, section, toggle, untitled};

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
    let e = cx.new(|cx: &mut Context<OverlayRows>| OverlayRows {
        _sub: Some(cx.observe(&overlay, |_, _, cx| cx.notify())),
    });
    cx.set_global(RowsGlobal(e.clone()));
    Some(e)
}

/// The page exists here
pub fn available() -> bool {
    cfg!(windows)
}

/// The voice list as it is set now, with you and two friends
fn sample(o: &super::Overlay, c: &OverlayConfig, cx: &App) -> gpui::AnyElement {
    let right = c.overlay_corner == 1 || c.overlay_corner == 3;
    let size = if c.overlay_big_avatars { 32. } else { 24. };
    let mut people = o.sample(cx);
    if c.overlay_speaking_only {
        people.retain(|p| p.speaking);
    }
    let rows = people.into_iter().map(|p| {
        let name = c.overlay_names == 0 || (c.overlay_names == 1 && p.speaking);
        div()
            .flex()
            .items_center()
            .when(right, |d| d.flex_row_reverse())
            .gap(px(6.))
            .child(super::view::OverlayView::pic(
                p.avatar.as_ref(),
                &p.name,
                size,
                p.speaking,
            ))
            .children(name.then(|| super::view::name_tag(&p, size, right, false)))
    });
    let mut d = div()
        .w_full()
        .min_h(px(132.))
        .p(px(16.))
        .rounded(px(12.))
        .bg(crate::ui::frame::tok::current().bg_app)
        .flex()
        .flex_col()
        .gap(px(4.))
        .children(rows);
    d = if right {
        d.items_end()
    } else {
        d.items_start()
    };
    if c.overlay_corner >= 2 {
        d = d.justify_end();
    }
    d.into_any_element()
}

fn change(
    f: impl FnOnce(&mut OverlayConfig) + 'static,
) -> impl Fn(&mut Window, &mut App) + 'static {
    let f = std::cell::RefCell::new(Some(f));
    move |_, cx| {
        let Some(f) = f.borrow_mut().take() else {
            return;
        };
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
        let Some(o) = super::get(cx) else {
            return div().into_any_element();
        };
        let c = o.read(cx).config.clone();
        // a switch row: the whole row and its switch flip the value
        let switch = |id: &'static str,
                      icon: L,
                      title: String,
                      desc: Option<String>,
                      on: bool,
                      f: fn(&mut OverlayConfig, bool)| {
            let mut r = row(id, title)
                .icon(icon)
                .on_click(move |w, cx| set(f)(!on, w, cx))
                .control(toggle(
                    &p,
                    gpui::SharedString::from(format!("{id}-t")),
                    on,
                    set(f),
                ));
            if let Some(d) = desc {
                r = r.description(d);
            }
            r
        };
        let mut page = parts::page().child(
            untitled()
                .description(t("Who is in your call and new messages over your game. Press its key in a game for the call's controls and a chat."))
                .row(switch(
                    "ov-on",
                    L::Gamepad2,
                    t("Show the overlay over games").into_owned(),
                    Some(t("Names and pictures of the people in your call, with a ring around whoever speaks.").into_owned()),
                    c.overlay,
                    |c, on| c.overlay = on,
                ))
                .render(&p),
        );
        if !c.overlay {
            return page.into_any_element();
        }

        // one game's own switch
        let game_row = |id: String,
                        name: String,
                        icon: Option<std::sync::Arc<gpui::RenderImage>>,
                        now: bool| {
            let on = !c.game_off(&id);
            let flip = move |id: String, name: String| {
                move |cx: &mut App| {
                    if let Some(o) = super::get(cx) {
                        o.update(cx, |o, cx| o.change(|c| c.set_game(&id, &name, !on), cx));
                    }
                }
            };
            let (a, b) = (
                flip(id.clone(), name.clone()),
                flip(id.clone(), name.clone()),
            );
            let mut r = row(gpui::SharedString::from(format!("ov-game-{id}")), name)
                .on_click(move |_, cx| a(cx))
                .control(toggle(
                    &p,
                    gpui::SharedString::from(format!("ov-game-{id}-t")),
                    on,
                    move |_, _, cx| b(cx),
                ));
            r = match icon {
                Some(i) => r.icon_el(gpui::img(i).size(px(24.))),
                None => r.icon(L::Gamepad2),
            };
            if now {
                r = r.description(if on {
                    t("The overlay shows over this game.")
                } else {
                    t("The overlay is off for this game.")
                });
            }
            r
        };
        let running = o
            .read(cx)
            .running_game()
            .map(|g| (g.id.clone(), g.name.clone(), g.icon.clone()));
        if let Some((id, name, icon)) = running.clone() {
            page = page.child(
                section(t("Currently playing"))
                    .row(game_row(id, name, icon, true))
                    .render(&p),
            );
        }

        let key_menu = parts::select(
            &p,
            "ov-key-s",
            super::win::key_label(&c.overlay_key),
            200.,
            |menu, _, _| {
                let mut menu = menu;
                for (value, label) in super::win::KEYS {
                    menu = menu.item(SelectItem::new(label).on_click(move |_, w, cx| {
                        change(move |c| c.overlay_key = value.into())(w, cx)
                    }));
                }
                menu
            },
        );
        page = page.child(
            untitled()
                .row(
                    row("ov-key", t("Key to open it"))
                        .icon(L::Keyboard)
                        .description(t("Press it in a game for the call's controls and a chat. Esc or the key again goes back to the game."))
                        .control(key_menu),
                )
                .row(switch(
                    "ov-always",
                    L::AppWindow,
                    t("Also over other apps").into_owned(),
                    Some(t("Shows over every app in front, not only games.").into_owned()),
                    c.overlay_always,
                    |c, on| c.overlay_always = on,
                ))
                .render(&p),
        );

        let names = [
            t("Always").into_owned(),
            t("While speaking").into_owned(),
            t("Never").into_owned(),
        ];
        let names_label = names[c.overlay_names.min(2) as usize].clone();
        let names_menu = parts::select(&p, "ov-names-s", names_label, 200., move |menu, _, _| {
            let mut menu = menu;
            for (i, label) in names.iter().enumerate() {
                menu =
                    menu.item(SelectItem::new(label.clone()).on_click(move |_, w, cx| {
                        change(move |c| c.overlay_names = i as u8)(w, cx)
                    }));
            }
            menu
        });
        let corners = [
            t("Top left").into_owned(),
            t("Top right").into_owned(),
            t("Bottom left").into_owned(),
            t("Bottom right").into_owned(),
        ];
        let corner_label = corners[c.overlay_corner.min(3) as usize].clone();
        let corner_menu =
            parts::select(&p, "ov-corner-s", corner_label, 200., move |menu, _, _| {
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
        let try_it =
            parts::button(&p, "ov-try-b", t("Show"), Variant::Tonal).on_click(|_, _, cx| {
                if let Some(o) = super::get(cx) {
                    o.update(cx, |o, cx| o.preview(cx));
                }
            });
        let look = sample(o.read(cx), &c, cx);
        page = page.child(
            section(t("Voice list"))
                .child(look)
                .row(switch(
                    "ov-speaking",
                    L::AudioWaveform,
                    t("Only who is speaking").into_owned(),
                    Some(t("Lists a person only while they talk.").into_owned()),
                    c.overlay_speaking_only,
                    |c, on| c.overlay_speaking_only = on,
                ))
                .row(
                    row("ov-names", t("Names"))
                        .icon(L::CircleUser)
                        .control(names_menu),
                )
                .row(switch(
                    "ov-big",
                    L::Image,
                    t("Large pictures").into_owned(),
                    Some(t("Bigger pictures in the voice box.").into_owned()),
                    c.overlay_big_avatars,
                    |c, on| c.overlay_big_avatars = on,
                ))
                .row(
                    row("ov-corner", t("Corner"))
                        .icon(L::LayoutGrid)
                        .description(t(
                            "Where the voice box starts. Open the overlay to drag it anywhere.",
                        ))
                        .control(corner_menu),
                )
                .row(
                    row("ov-try", t("Try it"))
                        .icon(L::Eye)
                        .description(t("Shows sample people in that corner for ten seconds."))
                        .control(try_it),
                )
                .render(&p),
        );

        let mut notes = section(t("Notifications")).row(switch(
            "ov-notes",
            L::Bell,
            t("New messages over the game").into_owned(),
            Some(t("Direct messages and mentions show for a few seconds. Open the overlay and click one to answer.").into_owned()),
            c.overlay_notifications,
            |c, on| c.overlay_notifications = on,
        ));
        if c.overlay_notifications {
            notes = notes
                .row(switch(
                    "ov-click",
                    L::MessageSquareText,
                    t("Click a message to answer").into_owned(),
                    Some(t("Works without opening the overlay first, while the game shows its mouse pointer.").into_owned()),
                    c.overlay_click,
                    |c, on| c.overlay_click = on,
                ))
                .row(switch(
                    "ov-beside",
                    L::Monitor,
                    t("Not while Zrzur is on another screen").into_owned(),
                    Some(t("With Zrzur open on a second screen beside the game, messages show there only, not over the game as well.").into_owned()),
                    c.overlay_quiet_beside,
                    |c, on| c.overlay_quiet_beside = on,
                ));
        }
        page = page.child(notes.render(&p));

        // turned off and not running now: the way back on
        let off: Vec<_> = c
            .overlay_off_games
            .iter()
            .filter(|g| running.as_ref().is_none_or(|r| r.0 != g.id))
            .cloned()
            .collect();
        if !off.is_empty() {
            page = page.child(
                section(t("Off for these games"))
                    .rows(off.into_iter().map(|g| game_row(g.id, g.name, None, false)))
                    .render(&p),
            );
        }

        let reset =
            parts::button(&p, "ov-reset-b", t("Reset"), Variant::Tonal).on_click(|_, w, cx| {
                change(|c: &mut OverlayConfig| c.moved_back(&super::config::WIDGETS))(w, cx)
            });
        page = page.child(
            untitled()
                .row(
                    row("ov-reset", t("Places on the screen"))
                        .icon(L::RotateCcw)
                        .description(t("Puts every part of the overlay back where it started."))
                        .control(reset),
                )
                .render(&p),
        );
        page.child(div().h_0()).into_any_element()
    }
}

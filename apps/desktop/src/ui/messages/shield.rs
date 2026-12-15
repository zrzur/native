//! Zrzur Shield for media: `elements/Shielded.tsx`, `elements/ShieldedMedia.tsx`
//! and `client/shield.ts` (`mediaShield`, `mediaShieldMode`, `mediaShieldFor`).
//!
//! A picture or video from someone who isn't a friend, in a direct message
//! or a group, is covered (`blur`) or left out (`block`). Under 18 it is
//! blur and can't be turned off; adults have it off until they choose. The
//! native app has no device setting for the choice yet (see
//! `native-test/WIRING-TODO.md`), so adults get "off" and minors "blur".
//!
//! GPUI has no blur filter: the covered picture is not drawn at all under
//! the cover, which is the safer of the two.

use std::collections::HashSet;

use gpui::{
    AnyElement, App, Entity, FontWeight, InteractiveElement, IntoElement, MouseButton, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, div, px,
};
use gpui_component::v_flex;
use zrzur_core::models as v0;
use zrzur_i18n::t;

use crate::state::AppState;
use crate::theme::Palette;
use crate::ui::chat::tokens;
use crate::ui::menus::icons;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Shield {
    Blur,
    Block,
}

/// `mediaShieldMode()`: minors blur (or block when chosen), adults off.
fn mode(cx: &App) -> Option<Shield> {
    (crate::ui::gates::mature_access(cx) == crate::ui::gates::Mature::Minor).then_some(Shield::Blur)
}

/// `mediaShieldFor(message)`: covered only in DMs and groups, never your own
/// media or a friend's.
pub fn shield_for(state: &Entity<AppState>, channel: &str, author: &str, cx: &App) -> Option<Shield> {
    let mode = mode(cx)?;
    let s = state.read(cx);
    let dm = matches!(s.store.channels.get(channel), Some(v0::Channel::DirectMessage { .. } | v0::Channel::Group { .. }));
    if !dm || s.store.me.as_deref() == Some(author) {
        return None;
    }
    let friend = s.store.users.get(author).is_some_and(|u| u.relationship == v0::RelationshipStatus::Friend);
    (!friend).then_some(mode)
}

/// Covers the user pressed Show on (for this run of the app).
#[derive(Default)]
struct Shown(HashSet<String>);
impl gpui::Global for Shown {}

/// `Shielded`: the media as it is, or under the cover. `key` names this
/// media (file id); `w`×`h` is the box it fills (`fill`).
pub fn shielded(key: &str, shield: Option<Shield>, w: f32, h: f32, child: AnyElement, p: &Palette, cx: &App) -> AnyElement {
    let Some(shield) = shield else { return child };
    let shown = cx.try_global::<Shown>().is_some_and(|s| s.0.contains(key));
    match shield {
        Shield::Blur if shown => child,
        Shield::Block => div()
            .w(px(w))
            .h(px(h))
            .max_w_full()
            .flex()
            .items_center()
            .justify_center()
            .gap(px(8.))
            .px(px(16.))
            .py(px(12.))
            .text_size(px(13.))
            .line_height(px(18.))
            .text_color(p.fg_secondary)
            .bg(p.boxed)
            .border_1()
            .border_color(p.border_soft)
            .rounded(px(8.))
            .child(icons::icon("eye-slash", 20., p.fg_secondary))
            .child(t("Media hidden by Zrzur Shield").into_owned())
            .into_any_element(),
        Shield::Blur => {
            let key = key.to_owned();
            let hover = p.hover;
            v_flex()
                .id(SharedString::from(format!("shield:{key}")))
                .w(px(w))
                .h(px(h))
                .min_h(px(120.))
                .max_w_full()
                .overflow_hidden()
                .rounded(px(8.))
                .items_center()
                .justify_center()
                .gap(px(8.))
                .p(px(12.))
                .text_center()
                .text_size(px(13.))
                .line_height(px(18.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(p.fg_primary)
                .bg(p.boxed)
                // the cover is the only thing to press while it is up
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(|_, _, cx| cx.stop_propagation())
                .child(icons::icon("shield-check", 20., p.fg_primary))
                .child({
                    let text = t("Zrzur Shield blurred this because it's from someone who isn't your friend.").into_owned();
                    // Arabic wraps through BidiText (plain text puts the lines in reverse order)
                    if crate::ui::is_rtl() {
                        div().w_full().child(crate::ui::bidi_text::BidiText::new(SharedString::from(format!("shield-text:{key}")), text))
                    } else {
                        div().child(text)
                    }
                })
                .child(
                    div()
                        .id(SharedString::from(format!("shield-show:{key}")))
                        .px(px(16.))
                        .py(px(6.))
                        .min_h(px(32.))
                        .flex()
                        .items_center()
                        .rounded_full()
                        .font_weight(FontWeight::SEMIBOLD)
                        .bg(tokens::popover_bg())
                        .border_1()
                        .border_color(p.border_soft)
                        .cursor_pointer()
                        .hover(move |d| d.bg(hover))
                        .child(t("Show").into_owned())
                        .on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            if !cx.has_global::<Shown>() {
                                cx.set_global(Shown::default());
                            }
                            cx.global_mut::<Shown>().0.insert(key.clone());
                            cx.refresh_windows();
                        }),
                )
                .into_any_element()
        }
    }
}


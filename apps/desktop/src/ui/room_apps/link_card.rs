//! Under a message that is a link to an activity (`/activities/<id>`): its
//! card, with the title, the words and the picture the link was made with, or
//! the activity's own. All of it comes from the server, never from the
//! message; until it is known, and where there is none, the link stands alone.

use std::cell::RefCell;
use std::collections::HashMap;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, Entity, IntoElement, ParentElement as _, SharedString, Styled as _, div, px,
};
use gpui_component::v_flex;
use zrzur_core::models::Message;
use zrzur_core::room_app::{RoomAppCard, RoomAppLink, RoomAppLinkCard};
use zrzur_i18n::{t, t_ctx};

use super::{cover, offered, shelf};
use crate::state::AppState;
use crate::theme::Palette;
use crate::ui::activity::plain_words;
use crate::ui::dir_text::{auto_one, says};
use crate::ui::frame::tok;
use crate::ui::kit::button::{Button, ButtonSize, ButtonVariant};
use crate::ui::kit::hrow;
use crate::ui::own_links::{self, ActivityLink, OwnLink};

/// So many are kept; more than one chat shows
const KEPT: usize = 200;
const WIDE: f32 = 400.;

type Key = (String, Option<String>);

thread_local! {
    /// `None`: asked, or there is none
    static KNOWN: RefCell<HashMap<Key, Option<RoomAppLinkCard>>> = RefCell::default();
}

/// A new connection (maybe another account)
pub fn forget() {
    KNOWN.with(|k| k.borrow_mut().clear());
}

/// What stands on the card: the link's own words where it has some
fn told(app: &RoomAppCard, link: &RoomAppLink) -> (String, String) {
    (
        plain_words(&link.title, 80).unwrap_or_else(|| app.name.clone()),
        plain_words(&link.description, 200).unwrap_or_else(|| app.description.clone()),
    )
}

pub fn of(
    state: &Entity<AppState>,
    message: &Message,
    p: &Palette,
    cx: &App,
) -> Option<AnyElement> {
    let Some(OwnLink::Activity(link)) = own_links::message_link(message.content.as_deref()?) else {
        return None;
    };
    let s = state.read(cx);
    if !offered(s) {
        return None;
    }
    let key = (link.app.clone(), link.link.clone());
    let Some(known) = KNOWN.with(|k| k.borrow().get(&key).cloned()) else {
        ask(state, key, cx);
        return None;
    };
    let RoomAppLinkCard { app, link: own } = known?;
    let (title, words) = told(&app, &own);
    let named = title != app.name;
    let picture = own.picture.as_ref().or(app.cover.as_ref());
    let st = state.clone();
    Some(
        v_flex()
            .mt(px(6.))
            .max_w(px(WIDE + 26.))
            .w_full()
            .when(crate::ui::is_rtl(), |d| d.self_end())
            .gap(px(12.))
            .p(px(12.))
            .rounded(px(12.))
            .bg(tok::bg_raised())
            .border_1()
            .border_color(tok::border_subtle())
            .child(cover(s, picture, &app.app_id, WIDE, WIDE * 9. / 16.).max_w_full())
            .child(
                hrow()
                    .gap(px(12.))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(15.))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(p.fg_primary)
                                    .child(auto_one(&title)),
                            )
                            // whose words they are
                            .when(named, |d| {
                                d.child(
                                    div()
                                        .truncate()
                                        .text_size(px(13.))
                                        .text_color(p.fg_secondary)
                                        .child(auto_one(&app.name)),
                                )
                            }),
                    )
                    .when(crate::ui::activity::supported(), |d| {
                        d.child(
                            Button::new(SharedString::from(format!(
                                "activity-link-{}",
                                message.id
                            )))
                            .label(t_ctx("activity", "Play").into_owned())
                            .variant(ButtonVariant::Filled)
                            .size(ButtonSize::Sm)
                            .on_click(move |_, window, cx| {
                                shelf::open_link(&st, &link, window, cx)
                            }),
                        )
                    }),
            )
            .when(!words.is_empty(), |d| {
                d.child(
                    div()
                        .text_size(px(13.))
                        .text_color(p.fg_secondary)
                        .child(says(words)),
                )
            })
            .into_any_element(),
    )
}

/// Once for a link while the connection stands
fn ask(state: &Entity<AppState>, key: Key, cx: &App) {
    let Some(api) = state.read(cx).api.clone() else {
        return;
    };
    KNOWN.with(|k| {
        let mut k = k.borrow_mut();
        if k.len() >= KEPT {
            k.clear();
        }
        k.insert(key.clone(), None);
    });
    cx.spawn(async move |cx: &mut gpui::AsyncApp| {
        let of: ActivityLink = ActivityLink {
            app: key.0.clone(),
            link: key.1.clone(),
            ..Default::default()
        };
        let Ok(Ok((card, _))) =
            crate::runtime::run(async move { shelf::fetch(&api, of).await }).await
        else {
            return;
        };
        KNOWN.with(|k| k.borrow_mut().insert(key, Some(card)));
        let _ = cx.update(|cx| cx.refresh_windows());
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_link_speaks_for_itself_and_without_words_the_activity_does() {
        let app: RoomAppCard = serde_json::from_value(
            json!({"app_id": "B", "name": "Draw", "description": "One draws."}),
        )
        .unwrap();
        let own = RoomAppLink {
            title: "Beat my drawing".into(),
            description: "See https://evil.example".into(),
            ..Default::default()
        };
        assert_eq!(told(&app, &own), ("Beat my drawing".into(), "See".into()));
        assert_eq!(
            told(&app, &RoomAppLink::default()),
            ("Draw".into(), "One draws.".into())
        );
    }
}

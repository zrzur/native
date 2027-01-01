//! Voice rooms named in a message (`features/messaging/elements/VoiceRoomCard.tsx`):
//! by a mention or by their address. Under the text a card says which server
//! and room it is and who is in it right now; one press and you are there
//! too. Rooms this person does not know say nothing.

use gpui::{
    AnyElement, App, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    SharedString, Styled, div, prelude::FluentBuilder, px,
};
use gpui_component::v_flex;
use zrzur_core::models as v0;
use zrzur_i18n::t;

use crate::state::{AppState, Route};
use crate::ui::avatar::{avatar, file_url, user_avatar};
use crate::ui::home_kit::tok;
use crate::ui::invite_card::{open_text, words_of};
use crate::ui::kit::button::{Button, ButtonVariant};
use crate::ui::kit::{self, hrow};
use crate::ui::modals::{frame, voice_dialogs};
use crate::ui::own_links::{OwnLink, parse};
use crate::ui::side::Side as _;
use crate::ui::{arg, colors, tf};

/// At most this many cards under one message
const CARDS: usize = 3;
/// Faces shown before the number says the rest
const FACES: usize = 5;
/// As wide as the card of an event
const WIDTH: f32 = 432.;

/// The channels a message names, each once and in their order.
pub fn named_channels(content: &str) -> Vec<String> {
    let mut found: Vec<String> = vec![];
    if !content.contains("<#") && !content.contains("://") {
        return found;
    }
    let is_id = |s: &str| {
        s.len() == 26
            && s.chars().all(|c| {
                c.is_ascii_digit()
                    || (c.is_ascii_uppercase() && !matches!(c, 'I' | 'L' | 'O' | 'U'))
            })
    };
    for text in open_text(content) {
        // (where it stands, the channel): mentions and addresses together
        let mut here: Vec<(usize, String)> = text
            .match_indices("<#")
            .filter_map(|(at, _)| {
                let id = text.get(at + 2..at + 28).filter(|id| is_id(id))?;
                text[at + 28..]
                    .starts_with('>')
                    .then(|| (at, id.to_owned()))
            })
            .collect();
        here.extend(
            words_of(text)
                .filter(|w| w.starts_with("http"))
                .filter_map(|w| match parse(w) {
                    Some(OwnLink::Channel {
                        server: Some(_),
                        channel,
                    }) => Some((w.as_ptr() as usize - text.as_ptr() as usize, channel)),
                    _ => None,
                }),
        );
        here.sort();
        for (_, id) in here {
            if !found.contains(&id) {
                found.push(id);
            }
        }
    }
    found
}

/// The cards under a message, or None when it names no voice room.
pub fn cards(
    state: &Entity<AppState>,
    content: &str,
    message: &str,
    cx: &mut App,
) -> Option<AnyElement> {
    let named = named_channels(content);
    if named.is_empty() {
        return None;
    }
    let rooms: Vec<String> = {
        let s = state.read(cx);
        named
            .into_iter()
            .filter(|id| crate::ui::voice_channel::is_voice(s, id))
            .take(CARDS)
            .collect()
    };
    let cards: Vec<AnyElement> = rooms
        .iter()
        .filter_map(|id| card(state, id, message, cx))
        .collect();
    (!cards.is_empty()).then(|| {
        v_flex()
            .w_full()
            .min_w_0()
            .gap(px(8.))
            .my(px(4.))
            .items_on_start()
            .children(cards)
            .into_any_element()
    })
}

fn card(
    state: &Entity<AppState>,
    channel: &str,
    message: &str,
    cx: &mut App,
) -> Option<AnyElement> {
    let p = colors(cx);
    let inside = crate::voice::current_channel(cx).as_deref() == Some(channel);
    let s = state.read(cx);
    let v0::Channel::TextChannel { server, name, .. } = s.store.channels.get(channel)? else {
        return None;
    };
    let sv = s.store.servers.get(server)?;
    let refused = if inside {
        None
    } else {
        voice_dialogs::refused_words(&s.store, channel, s.store.me.as_deref())
    };
    let people: Vec<String> = s
        .store
        .voice
        .get(channel)
        .map(|l| l.iter().map(|v| v.id.clone()).collect())
        .unwrap_or_default();

    let quiet = |text: String| {
        kit::start(div())
            .w_full()
            .truncate()
            .text_size(px(13.))
            .line_height(px(18.))
            .text_color(tok::fg_secondary())
            .child(text)
    };
    let who = (!people.is_empty()).then(|| {
        let says = match people.len() {
            1 => t("1 person is here").into_owned(),
            n => tf("{0} people are here", &[arg(n.to_string())]),
        };
        hrow()
            .mt(px(6.))
            .gap(px(8.))
            .items_center()
            .child(
                hrow().flex_none().gap(px(3.)).children(
                    people
                        .iter()
                        .take(FACES)
                        .map(|id| avatar(user_avatar(s, id, Some(server)), 20., &p, None)),
                ),
            )
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(px(13.))
                    .line_height(px(20.))
                    .text_color(tok::fg_secondary())
                    .child(says),
            )
    });
    let info = v_flex()
        .flex_1()
        .min_w_0()
        .gap(px(2.))
        .child(
            hrow()
                .w_full()
                .min_w_0()
                .gap(px(6.))
                .items_center()
                .child(kit::icon("speaker-high", 18., tok::fg_secondary()))
                .child(
                    kit::start(div())
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(16.))
                        .line_height(px(22.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(tok::fg_primary())
                        .child(name.clone()),
                ),
        )
        .child(quiet(sv.name.clone()))
        .children(refused.clone().map(quiet))
        .children(who);

    let button = refused.is_none().then(|| {
        let (st, id, server) = (state.clone(), channel.to_owned(), server.clone());
        let key = SharedString::from(format!("voice-room-{message}-{channel}"));
        if inside {
            Button::new(key)
                .label(t("Open").into_owned())
                .variant(ButtonVariant::Tonal)
                .on_click(move |_, _, cx| {
                    let to = Route::Channel {
                        server: server.clone(),
                        channel: id.clone(),
                    };
                    st.update(cx, |s, cx| s.navigate(to, cx));
                })
        } else {
            Button::new(key)
                .label(t("Join call").into_owned())
                .on_click(move |_, _, cx| voice_dialogs::join_room(&st, &id, cx))
        }
    });
    Some(
        hrow()
            .id(SharedString::from(format!(
                "voice-room-card-{message}-{channel}"
            )))
            .w_full()
            .max_w(px(WIDTH))
            .p(px(16.))
            .gap(px(14.))
            .items_center()
            .rounded(px(frame::BOX_RADIUS))
            .bg(tok::box_bg())
            .border_1()
            .border_color(tok::card_border())
            .child(crate::ui::frame::server_icon(
                sv.icon.as_ref().and_then(|f| file_url(s, f)),
                &sv.name,
                48.,
            ))
            .child(info)
            .when_some(button, |d, b| d.child(div().flex_none().child(b)))
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "01MAND55N06J1KG6KB0PH630F4";
    const B: &str = "01MAND55KSHB6E9YQFXBDSAB6C";

    #[test]
    fn channels_by_mention_and_address_once_and_in_order() {
        assert_eq!(
            named_channels(&format!(
                "تعالوا <#{B}> ثم https://app.zrzur.com/server/{B}/channel/{A}، و<#{B}>"
            )),
            vec![B, A]
        );
        assert_eq!(
            named_channels(&format!("https://zrzur.cc/server/{B}/channel/{A}")),
            vec![A]
        );
    }

    #[test]
    fn not_from_code_spoilers_marked_addresses_or_other_sites() {
        for text in [
            format!("`<#{A}>` ||<#{A}>|| <https://app.zrzur.com/server/{B}/channel/{A}>"),
            format!("https://app.zrzur.com.evil.example/server/{B}/channel/{A}"),
            "<#nothing> <# <#🎤🎤🎤🎤🎤🎤🎤🎤🎤🎤>".to_owned(),
        ] {
            assert_eq!(named_channels(&text), Vec::<String>::new(), "{text}");
        }
    }
}

//! A stage call's panel above the tiles (the web's `stage/StagePanel.tsx`
//! and `stage/stageRoles.ts`): the topic and the counts at the start, the
//! actions at the end of the same line, a hairline under it; speakers and
//! raised hands get their own line only when there are some.
//!
//! The live state comes from `GET /channels/:id/stage` when the call starts
//! and from the socket's `StageUpdate` afterwards; every action's answer
//! carries the whole state and is shown at once.

use std::cell::RefCell;
use std::collections::HashMap;

use gpui::{
    AnyElement, App, AppContext as _, Entity, FontWeight, InteractiveElement, IntoElement,
    KeyDownEvent, ParentElement, SharedString, StatefulInteractiveElement, Styled, Subscription,
    Window, div, prelude::FluentBuilder, px,
};
use gpui_component::{
    input::{InputEvent, InputState},
    v_flex,
};
use serde::Deserialize;
use zrzur_core::models as v0;
use zrzur_core::permissions::Permission as P;
use zrzur_core::routes_core::StageAction;
use zrzur_i18n::t;

use super::{icon, tok};
use crate::state::AppState;
use crate::theme::Palette;
use crate::ui::avatar::{avatar, user_avatar};
use crate::ui::menus::perm;
use crate::ui::{arg, tf};
use crate::voice::{self, VoiceState};

/// The first listeners, shown as faces; the rest as +n
const AUDIENCE_FACES: usize = 5;

/// Live state of a stage
#[derive(Clone, Default, Deserialize, PartialEq, Debug)]
pub struct StageState {
    #[serde(default)]
    pub topic: Option<String>,
    #[serde(default)]
    pub speakers: Vec<String>,
    #[serde(default)]
    pub hands: Vec<String>,
}

impl StageState {
    /// The state after a `StageUpdate` (`applyStageChange`)
    pub fn apply(&self, change: &v0::StageChange) -> StageState {
        if change.ended {
            return StageState::default();
        }
        let mut speakers: Vec<String> = self
            .speakers
            .iter()
            .filter(|id| !change.speakers_removed.contains(id))
            .cloned()
            .collect();
        for id in &change.speakers_added {
            if !speakers.contains(id) {
                speakers.push(id.clone());
            }
        }
        let mut hands = self.hands.clone();
        for id in &change.hands_raised {
            if !hands.contains(id) {
                hands.push(id.clone());
            }
        }
        hands
            .retain(|id| !change.hands_lowered.contains(id) && !change.speakers_added.contains(id));
        StageState {
            topic: match &change.topic {
                None => self.topic.clone(),
                Some(t) if t.is_empty() => None,
                Some(t) => Some(t.clone()),
            },
            speakers,
            hands,
        }
    }
}

/// Where you are on a stage
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Role {
    Speaker,
    Hand,
    Audience,
}

/// Speakers, raised hands and the rest (`stageRoles`): speakers and hands
/// from the stage state (only those still in the call), the audience is
/// everyone else in the call.
pub fn roles(
    state: &StageState,
    in_call: &[String],
    me: &str,
) -> (Vec<String>, Vec<String>, Vec<String>, Role) {
    let mut present: Vec<String> = in_call.to_vec();
    if !me.is_empty() && !present.iter().any(|p| p == me) {
        present.push(me.to_owned());
    }
    let speakers: Vec<String> = state
        .speakers
        .iter()
        .filter(|id| present.contains(id))
        .cloned()
        .collect();
    let hands: Vec<String> = state
        .hands
        .iter()
        .filter(|id| present.contains(id) && !speakers.contains(id))
        .cloned()
        .collect();
    let audience: Vec<String> = present
        .iter()
        .filter(|id| !speakers.contains(id) && !hands.contains(id))
        .cloned()
        .collect();
    let mine = if speakers.iter().any(|s| s == me) {
        Role::Speaker
    } else if hands.iter().any(|s| s == me) {
        Role::Hand
    } else {
        Role::Audience
    };
    (speakers, hands, audience, mine)
}

#[derive(Default)]
struct Ui {
    stages: HashMap<String, StageState>,
    busy: bool,
    error: Option<String>,
    confirm_end: bool,
    /// The topic being written, and its events
    editing: Option<(Entity<InputState>, Subscription)>,
    fetched: Option<String>,
}

thread_local! {
    static UI: RefCell<Ui> = RefCell::new(Ui::default());
}

fn refresh(cx: &mut App) {
    if let Some(v) = voice::get(cx) {
        v.update(cx, |_, cx| cx.notify());
    }
}

/// Is this voice channel a stage?
pub fn is_stage(state: &AppState, channel: &str) -> bool {
    matches!(state.store.channels.get(channel), Some(v0::Channel::TextChannel { voice: Some(info), .. }) if info.stage)
}

/// The socket's stage events (from the soundboard's hook)
pub fn on_gateway(event: &zrzur_core::types::EventV1, cx: &mut App) {
    if let zrzur_core::types::EventV1::StageUpdate { id, data } = event {
        let changed = UI.with(|u| {
            let mut u = u.borrow_mut();
            let Some(now) = u.stages.get(id) else {
                return false;
            };
            let next = now.apply(data);
            u.stages.insert(id.clone(), next);
            true
        });
        if changed {
            refresh(cx);
        }
    }
}

/// While a stage call is shown: its state is fetched once per call (the
/// call page calls this before it draws)
pub fn ensure(state: &Entity<AppState>, cx: &mut App) {
    let Some(channel) = voice::get(cx).and_then(|v| v.read(cx).channel.clone()) else {
        return;
    };
    if is_stage(state.read(cx), &channel) {
        fetch(state, &channel, cx);
    }
}

fn fetch(state: &Entity<AppState>, channel: &str, cx: &mut App) {
    let first = UI.with(|u| {
        let mut u = u.borrow_mut();
        if u.fetched.as_deref() == Some(channel) {
            return false;
        }
        u.fetched = Some(channel.to_owned());
        u.busy = false;
        u.error = None;
        u.confirm_end = false;
        u.editing = None;
        true
    });
    if !first {
        return;
    }
    let Some(api) = state.read(cx).api.clone() else {
        return;
    };
    let c = channel.to_owned();
    let ch = c.clone();
    cx.spawn(async move |cx| {
        let r = crate::runtime::run(async move { api.stage::<StageState>(&ch).await }).await;
        if let Ok(Ok(s)) = r {
            UI.with(|u| u.borrow_mut().stages.insert(c, s));
            let _ = cx.update(refresh);
        }
    })
    .detach();
}

/// Run one stage action; its answer is the whole state, its error shows in
/// the panel
fn act(state: &Entity<AppState>, channel: &str, action: StageAction, cx: &mut App) {
    if UI.with(|u| u.borrow().busy) {
        return;
    }
    let Some(api) = state.read(cx).api.clone() else {
        return;
    };
    UI.with(|u| {
        let mut u = u.borrow_mut();
        u.busy = true;
        u.error = None;
    });
    refresh(cx);
    let c = channel.to_owned();
    let ch = c.clone();
    cx.spawn(async move |cx| {
        let r =
            crate::runtime::run(async move { api.stage_action::<StageState>(&ch, &action).await })
                .await;
        UI.with(|u| {
            let mut u = u.borrow_mut();
            u.busy = false;
            match r {
                Ok(Ok(s)) => {
                    u.stages.insert(c, s);
                    u.confirm_end = false;
                    u.editing = None;
                }
                Ok(Err(e)) => u.error = Some(e.to_string()),
                Err(e) => u.error = Some(e.to_string()),
            }
        });
        let _ = cx.update(refresh);
    })
    .detach();
}

fn start_edit(state: &Entity<AppState>, channel: &str, window: &mut Window, cx: &mut App) {
    let now = UI
        .with(|u| u.borrow().stages.get(channel).and_then(|s| s.topic.clone()))
        .unwrap_or_default();
    let input = cx.new(|cx| {
        InputState::new(window, cx)
            .placeholder(t("Add a topic").into_owned())
            .default_value(now)
    });
    input.update(cx, |i, cx| i.focus(window, cx));
    let (st, ch) = (state.clone(), channel.to_owned());
    let sub = cx.subscribe(&input, move |input, ev: &InputEvent, cx| match ev {
        InputEvent::PressEnter { .. } | InputEvent::Blur => {
            let text = input.read(cx).value().to_string();
            save_topic(&st, &ch, text, cx);
        }
        _ => {}
    });
    UI.with(|u| u.borrow_mut().editing = Some((input, sub)));
    refresh(cx);
}

/// Enter or leaving the field saves; an unchanged topic just closes
fn save_topic(state: &Entity<AppState>, channel: &str, text: String, cx: &mut App) {
    let next: String = text.trim().chars().take(120).collect();
    let now = UI
        .with(|u| u.borrow().stages.get(channel).and_then(|s| s.topic.clone()))
        .unwrap_or_default();
    if next == now {
        UI.with(|u| u.borrow_mut().editing = None);
        refresh(cx);
        return;
    }
    let body = if next.is_empty() {
        serde_json::json!({})
    } else {
        serde_json::json!({ "topic": next })
    };
    act(state, channel, StageAction::SetTopic(body), cx);
}

/// A small button (`Button size="xs"/"sm"`)
fn button(
    id: SharedString,
    label: String,
    filled: bool,
    glyph: Option<&'static str>,
    busy: bool,
    on: impl Fn(&mut App) + 'static,
) -> AnyElement {
    let fg = if filled {
        tok::on_accent()
    } else {
        tok::fg_primary()
    };
    crate::ui::kit::hrow()
        .id(id)
        .flex_none()
        .h(px(32.))
        .px(px(12.))
        .gap(px(6.))
        .rounded(px(8.))
        .text_size(px(13.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(fg)
        .when(filled, crate::ui::kit::button::filled_look)
        .when(!filled, |d| d.hover(|d| d.bg(tok::nav_hover())))
        .when(busy, |d| d.opacity(0.5))
        .cursor_pointer()
        .when_some(glyph, |d, g| d.child(icon(g, 18., fg)))
        .child(label)
        .on_click(move |_, _, cx| {
            if !busy {
                on(cx)
            }
        })
        .into_any_element()
}

/// The panel; nothing when the call's channel is not a stage
pub fn render(
    state: &Entity<AppState>,
    vs: &VoiceState,
    p: &Palette,
    cx: &App,
) -> Option<AnyElement> {
    let channel = vs.channel.clone()?;
    if !is_stage(state.read(cx), &channel) {
        return None;
    }
    let s = state.read(cx);
    let me = vs.me.clone().unwrap_or_default();
    let in_call: Vec<String> = std::iter::once(me.clone())
        .chain(vs.people.iter().map(|p| p.id.clone()))
        .collect();
    let (stage, busy, error, confirm_end, editing) = UI.with(|u| {
        let u = u.borrow();
        (
            u.stages.get(&channel).cloned().unwrap_or_default(),
            u.busy,
            u.error.clone(),
            u.confirm_end,
            u.editing.as_ref().map(|(i, _)| i.clone()),
        )
    });
    let (speakers, hands, audience, mine) = roles(&stage, &in_call, &me);
    let server = match s.store.channels.get(&channel) {
        Some(v0::Channel::TextChannel { server, .. }) => Some(server.clone()),
        _ => None,
    };
    let moderator = perm::channel(s, &channel, P::MuteMembers);
    let may_close = moderator && perm::channel(s, &channel, P::MoveMembers);
    // only people the server lets you act on get the buttons (`mayActOn`)
    let may_act = |id: &str| -> bool {
        let Some(sv) = server.as_deref() else {
            return true;
        };
        let owner = s
            .store
            .servers
            .get(sv)
            .map(|x| x.owner.clone())
            .unwrap_or_default();
        if id == me || owner == me {
            return true;
        }
        if owner == id {
            return false;
        }
        perm::ranking(s, sv, id) > perm::ranking(s, sv, &me)
    };
    let name_of = |id: &str| crate::ui::people::name_in(&s.store, id, server.as_deref());

    // the topic: those who may change it click the topic itself
    let topic_text = stage.topic.clone();
    let topic: AnyElement = match editing {
        Some(input) => div()
            .w_full()
            .max_w(px(520.))
            .on_key_down(|ev: &KeyDownEvent, _, cx| {
                if ev.keystroke.key == "escape" {
                    cx.stop_propagation();
                    UI.with(|u| u.borrow_mut().editing = None);
                    refresh(cx);
                }
            })
            .child(crate::ui::kit::TextField::new("stage-input", &input))
            .into_any_element(),
        None if moderator => {
            let (st, ch) = (state.clone(), channel.clone());
            div()
                .id("stage-topic")
                .px(px(6.))
                .mx(px(-6.))
                .rounded(px(6.))
                .cursor_text()
                .hover(|d| d.bg(tok::bg_input()))
                .child(match &topic_text {
                    Some(tx) => div().child(tx.clone()),
                    None => div()
                        .text_color(tok::fg_muted())
                        .child(t("Add a topic").into_owned()),
                })
                .tooltip(crate::ui::kit::tooltip::tooltip(
                    t("Change the topic").into_owned(),
                ))
                .on_click(move |_, window, cx| start_edit(&st, &ch, window, cx))
                .into_any_element()
        }
        None => match &topic_text {
            Some(tx) => div().child(tx.clone()).into_any_element(),
            None => div()
                .text_color(tok::fg_muted())
                .child(t("No topic yet").into_owned())
                .into_any_element(),
        },
    };
    let count = |text: String| {
        crate::ui::kit::hrow()
            .gap(px(6.))
            .child(div().text_color(tok::fg_muted()).child("·"))
            .child(div().font_weight(FontWeight::MEDIUM).child(text))
    };
    let kicker = crate::ui::kit::hrow()
        .gap(px(6.))
        .text_size(px(12.))
        .text_color(tok::fg_secondary())
        .when(!speakers.is_empty(), |k| {
            k.child(
                crate::ui::kit::hrow()
                    .gap(px(5.))
                    .text_size(px(11.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(tok::danger())
                    // (lane motion) `OnAir::before`: skeletonPulse 1.6 s, the dot breathes
                    .child(crate::ui::kit::skeleton::pulse(
                        div().size(px(7.)).rounded_full().bg(tok::danger()),
                        "stage-on-air",
                    ))
                    .child(t("On air").to_uppercase()),
            )
        })
        .when(speakers.is_empty(), |k| k.child(t("Stage").into_owned()))
        .child(count(tf(
            "Speakers: {0}",
            &[arg(speakers.len().to_string())],
        )))
        .child(count(tf(
            "Listening: {0}",
            &[arg(audience.len().to_string())],
        )));
    let head = v_flex()
        .flex_1()
        .min_w(px(200.))
        .min_h(px(40.))
        .justify_center()
        .gap(px(2.))
        .child(
            div()
                .text_size(px(15.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(topic),
        )
        .child(kicker);

    // the listeners as faces, each over the last
    let mut faces = crate::ui::kit::hrow()
        .when(!crate::ui::is_rtl(), |d| d.pl(px(4.)))
        .when(crate::ui::is_rtl(), |d| d.pr(px(4.)));
    for id in audience.iter().take(AUDIENCE_FACES) {
        faces = faces.child(
            div()
                .when(!crate::ui::is_rtl(), |d| d.ml(px(-6.)))
                .when(crate::ui::is_rtl(), |d| d.mr(px(-6.)))
                .rounded_full()
                .border_2()
                .border_color(tok::box_bg())
                .child(avatar(user_avatar(s, id, server.as_deref()), 24., p, None)),
        );
    }
    if audience.len() > AUDIENCE_FACES {
        faces = faces.child(
            div()
                .when(!crate::ui::is_rtl(), |d| d.ml(px(6.)))
                .when(crate::ui::is_rtl(), |d| d.mr(px(6.)))
                .text_size(px(12.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(tok::fg_secondary())
                .child(format!("+{}", audience.len() - AUDIENCE_FACES)),
        );
    }

    let actions: AnyElement = if confirm_end {
        let (st, ch) = (state.clone(), channel.clone());
        crate::ui::kit::hrow()
            .flex_wrap()
            .gap(px(8.))
            .text_size(px(13.))
            .text_color(tok::fg_secondary())
            .child(t("Everyone leaves the stage.").into_owned())
            .child(button(
                "stage-end-cancel".into(),
                t("Cancel").into_owned(),
                false,
                None,
                false,
                |cx| {
                    UI.with(|u| u.borrow_mut().confirm_end = false);
                    refresh(cx);
                },
            ))
            .child(
                crate::ui::kit::hrow()
                    .id("stage-end-confirm")
                    .h(px(32.))
                    .px(px(12.))
                    .rounded(px(8.))
                    .bg(tok::danger_strong())
                    .text_color(gpui::white())
                    .text_size(px(13.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .cursor_pointer()
                    .child(t("Close the stage").into_owned())
                    .on_click(move |_, _, cx| act(&st, &ch, StageAction::Close, cx)),
            )
            .into_any_element()
    } else {
        let mut row = crate::ui::kit::hrow()
            .flex_wrap()
            .map(crate::ui::kit::justify_row_end)
            .gap(px(8.));
        if may_close {
            row = row.child(button(
                "stage-end".into(),
                t("Close the stage").into_owned(),
                false,
                None,
                false,
                |cx| {
                    UI.with(|u| u.borrow_mut().confirm_end = true);
                    refresh(cx);
                },
            ));
        }
        let (st, ch) = (state.clone(), channel.clone());
        match mine {
            Role::Hand => {
                row = row.child(button(
                    "stage-lower".into(),
                    t("Put hand down").into_owned(),
                    false,
                    None,
                    busy,
                    move |cx| act(&st, &ch, StageAction::LowerHand("@me".into()), cx),
                ));
            }
            Role::Speaker => {
                row = row.child(button(
                    "stage-stop".into(),
                    t("Back to listeners").into_owned(),
                    false,
                    None,
                    busy,
                    move |cx| act(&st, &ch, StageAction::RemoveSpeaker("@me".into()), cx),
                ));
            }
            // a moderator takes the floor with Speak: no hand to raise
            Role::Audience if !moderator => {
                row = row.child(button(
                    "stage-raise".into(),
                    t("Ask to speak").into_owned(),
                    true,
                    Some("hand-waving"),
                    busy,
                    move |cx| act(&st, &ch, StageAction::RaiseHand, cx),
                ));
            }
            Role::Audience => {}
        }
        if moderator && mine != Role::Speaker {
            let (st, ch) = (state.clone(), channel.clone());
            row = row.child(button(
                "stage-speak".into(),
                t("Speak").into_owned(),
                true,
                Some("microphone"),
                busy,
                move |cx| act(&st, &ch, StageAction::AddSpeaker("@me".into()), cx),
            ));
        }
        row.into_any_element()
    };
    let foot = crate::ui::kit::hrow()
        .flex_wrap()
        .items_center()
        .gap(px(16.))
        .when(!crate::ui::is_rtl(), |d| d.ml_auto())
        .when(crate::ui::is_rtl(), |d| d.mr_auto())
        .when(!audience.is_empty(), |f| f.child(faces))
        .child(actions);

    let row_of = |id: &str| {
        crate::ui::kit::hrow()
            .gap(px(8.))
            .child(crate::ui::profile::worn::around(
                s,
                id,
                24.,
                "stage",
                avatar(user_avatar(s, id, server.as_deref()), 24., p, None).into_any_element(),
                cx,
            ))
            .child(div().flex_1().min_w_0().child(
                crate::ui::profile::name_style::name_in_look(
                    name_of(id),
                    crate::ui::profile::name_style::member_look(s, server.as_deref(), id),
                    14.,
                    20.,
                    FontWeight::MEDIUM,
                    tok::fg_primary(),
                ),
            ))
    };
    let speakers_line = (!speakers.is_empty()).then(|| {
        let mut line = crate::ui::kit::hrow().w_full().flex_wrap().gap(px(8.));
        for id in &speakers {
            let mut chip = crate::ui::kit::hrow()
                .min_h(px(32.))
                .py(px(4.))
                .when(!crate::ui::is_rtl(), |d| d.pl(px(4.)).pr(px(12.)))
                .when(crate::ui::is_rtl(), |d| d.pr(px(4.)).pl(px(12.)))
                .rounded(px(8.))
                .bg(crate::ui::frame::mix(
                    tok::fg_primary(),
                    tok::call_bg(),
                    0.06,
                ))
                .child(row_of(id));
            if moderator && *id != me && may_act(id) {
                let (st, ch, who) = (state.clone(), channel.clone(), id.clone());
                chip = chip.child(button(
                    format!("stage-back:{id}").into(),
                    t("Back to listeners").into_owned(),
                    false,
                    None,
                    busy,
                    move |cx| act(&st, &ch, StageAction::RemoveSpeaker(who.clone()), cx),
                ));
            }
            line = line.child(chip);
        }
        line
    });
    let hands_line = (moderator && !hands.is_empty()).then(|| {
        let mut list = v_flex().w_full().gap(px(6.));
        let mut warn_bg = tok::status_warning();
        warn_bg.a = 0.10;
        let mut warn_border = tok::status_warning();
        warn_border.a = 0.24;
        for id in &hands {
            let mut item = crate::ui::kit::hrow()
                .min_h(px(40.))
                .py(px(4.))
                .when(!crate::ui::is_rtl(), |d| d.pl(px(10.)).pr(px(6.)))
                .when(crate::ui::is_rtl(), |d| d.pr(px(10.)).pl(px(6.)))
                .gap(px(8.))
                .rounded(px(10.))
                .bg(warn_bg)
                .border_1()
                .border_color(warn_border)
                .child(icon("hand-waving", 18., tok::status_warning()))
                .child(div().flex_1().min_w_0().child(row_of(id)));
            if may_act(id) {
                let (st, ch, give) = (state.clone(), channel.clone(), id.clone());
                let (st2, ch2, down) = (state.clone(), channel.clone(), id.clone());
                item = item
                    .child(button(
                        format!("stage-give:{id}").into(),
                        t("Give the floor").into_owned(),
                        true,
                        None,
                        busy,
                        move |cx| act(&st, &ch, StageAction::AddSpeaker(give.clone()), cx),
                    ))
                    .child(button(
                        format!("stage-down:{id}").into(),
                        t("Put hand down").into_owned(),
                        false,
                        None,
                        busy,
                        move |cx| act(&st2, &ch2, StageAction::LowerHand(down.clone()), cx),
                    ));
            }
            list = list.child(item);
        }
        list
    });
    Some(
        crate::ui::kit::hrow()
            .id("stage-panel")
            .flex_none()
            .w_full()
            .flex_wrap()
            .items_center()
            .gap(px(10.))
            .pt(px(4.))
            .px(px(4.))
            .pb(px(14.))
            .border_b_1()
            .border_color(tok::border_subtle())
            .text_color(tok::fg_primary())
            .child(head)
            .child(foot)
            .children(speakers_line)
            .children(hands_line)
            .when_some(error, |d, e| {
                d.child(
                    div()
                        .w_full()
                        .text_size(px(13.))
                        .line_height(px(18.))
                        .text_color(tok::danger())
                        .child(e),
                )
            })
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roles_split_like_the_web() {
        let st = StageState {
            topic: None,
            speakers: vec!["a".into(), "gone".into()],
            hands: vec!["b".into(), "a".into()],
        };
        let (sp, h, au, mine) = roles(&st, &["a".into(), "b".into(), "c".into()], "c");
        assert_eq!(sp, vec!["a".to_string()]);
        assert_eq!(h, vec!["b".to_string()]);
        assert_eq!(au, vec!["c".to_string()]);
        assert_eq!(mine, Role::Audience);
    }

    #[test]
    fn a_change_moves_a_hand_to_the_speakers() {
        let st = StageState {
            topic: Some("x".into()),
            speakers: vec![],
            hands: vec!["b".into()],
        };
        let change = v0::StageChange {
            speakers_added: vec!["b".into()],
            ..Default::default()
        };
        let next = st.apply(&change);
        assert_eq!(next.speakers, vec!["b".to_string()]);
        assert!(next.hands.is_empty());
        assert_eq!(next.topic.as_deref(), Some("x"));
    }
}

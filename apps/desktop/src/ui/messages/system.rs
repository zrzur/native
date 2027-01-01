//! A system message's row: `elements/SystemMessageIcon.tsx` (the mark in
//! the avatar column, its colour by type, the time as its tooltip),
//! `elements/SystemMessage.tsx`'s text with the people as mention pills,
//! `elements/PollEnded.tsx` (the reply when a poll closes) and
//! `elements/RaidAlert.tsx` (many joins in a short time; people who can
//! manage the server may pause invites for an hour).

use std::collections::HashMap;
use std::ops::Range;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, Entity, FontWeight, HighlightStyle, Hsla, InteractiveElement, IntoElement,
    ParentElement, SharedString, StatefulInteractiveElement, Styled, div, px,
};
use zrzur_core::models as v0;
use zrzur_core::permissions::{Permission, can};
use zrzur_i18n::{RichNode, t};

use crate::state::AppState;
use crate::theme::Palette;
use crate::ui::bidi_text::BidiText;
use crate::ui::chat::tokens;
use crate::ui::kit::{Button, ButtonSize, ButtonVariant};
use crate::ui::menus::icons;
use crate::ui::{arg, is_rtl, tf, time};

/// `SystemMessageIcon`: the icon name, whether it is filled, and its colour.
pub fn icon_of(m: &v0::SystemMessage, is_server: bool, p: &Palette) -> (&'static str, bool, Hsla) {
    use v0::SystemMessage as S;
    let primary = p.accent_text;
    match m {
        // (lane features) Maher's no-cross rule: the web's plus / x /
        // x-circle marks become the person glyphs (user-plus / user-minus)
        S::UserAdded { .. } => ("user-plus", false, primary),
        S::UserLeft { .. } if !is_server => ("minus", false, p.error),
        S::UserRemove { .. } => ("user-minus", false, primary),
        S::UserKicked { .. } => ("user-minus", false, p.error),
        S::UserBanned { .. } => ("warning-octagon", true, p.error),
        S::ChannelRenamed { .. } => ("hash", false, primary),
        S::ChannelDescriptionChanged { .. } => ("list", false, primary),
        S::ChannelIconChanged { .. } => ("image", true, primary),
        S::ChannelOwnershipChanged { .. } => ("key", true, primary),
        S::MessagePinned { .. } | S::MessageUnpinned { .. } => ("push-pin", false, primary),
        S::CallStarted { missed: true, .. } => ("phone-disconnect", false, primary),
        S::CallStarted { .. } => ("phone", false, primary),
        S::EventStarted { .. } => ("calendar", false, p.live),
        S::RaidAlert { .. } => ("warning-circle", false, p.warning),
        S::PollEnded { .. } => ("poll", false, primary),
        S::AutoModAlert { .. } => ("shield-check", false, p.warning),
        S::Text { .. } => ("chat-circle", false, p.fg_muted),
        // user_joined / user_left in a server: SystemMessageIcon's
        // arrow-right / arrow-left, in the type's colour
        S::UserJoined { .. } => ("arrow-right", false, primary),
        S::UserLeft { .. } => ("arrow-left", false, p.error),
        _ => ("chat-circle", false, p.fg_primary),
    }
}

/// `SystemMessageIcon`: 62 px column, the mark at its end, 12 px from the
/// text; the time (relative) as its tooltip.
pub fn system_icon(id: &str, m: &v0::SystemMessage, is_server: bool, p: &Palette) -> AnyElement {
    let (name, filled, color) = icon_of(m, is_server, p);
    let when = time::relative(time::ulid_ms(id) / 1000);
    let rtl = is_rtl();
    div()
        .id(SharedString::from(format!("sysicon:{id}")))
        .w(px(60.))
        .flex_none()
        .flex()
        .items_center()
        .when(!rtl, |d| d.justify_end().pr(px(12.)))
        .when(rtl, |d| d.justify_start().pl(px(12.)))
        .child(if filled {
            icons::filled(name, 16., color)
        } else {
            icons::icon(name, 16., color)
        })
        .tooltip(crate::ui::kit::tooltip::tooltip(when.clone()))
        .into_any_element()
}

/// Joins a translated `<N/>` message with names: the text, and the mention
/// pills' ranges.
fn rich(
    message: &str,
    names: &[String],
    p: &Palette,
) -> (String, Vec<(Range<usize>, HighlightStyle)>) {
    let pill = HighlightStyle {
        color: Some(p.mention_text),
        background_color: Some(tokens::mention_pill()),
        font_weight: Some(FontWeight::SEMIBOLD),
        ..Default::default()
    };
    let bold = HighlightStyle {
        font_weight: Some(FontWeight::BOLD),
        ..Default::default()
    };
    let mut text = String::new();
    let mut marks = Vec::new();
    fn walk(
        nodes: &[RichNode],
        names: &[String],
        pill: HighlightStyle,
        bold: HighlightStyle,
        text: &mut String,
        marks: &mut Vec<(Range<usize>, HighlightStyle)>,
    ) {
        for n in nodes {
            match n {
                RichNode::Text(s) => text.push_str(s),
                RichNode::Element {
                    index,
                    self_closing: true,
                    ..
                } => {
                    let start = text.len();
                    text.push_str(names.get(*index).map(String::as_str).unwrap_or(""));
                    marks.push((start..text.len(), pill));
                }
                RichNode::Element { children, .. } => {
                    let start = text.len();
                    walk(children, names, pill, bold, text, marks);
                    marks.push((start..text.len(), bold));
                }
            }
        }
    }
    walk(
        &zrzur_i18n::parse_rich(message),
        names,
        pill,
        bold,
        &mut text,
        &mut marks,
    );
    (text, marks)
}

/// `PollEnded.tsx`: the winning answer and its votes, a tie, or no votes.
pub fn poll_ended_text(question: &str, winners: &[String], votes: u32, total: u32) -> String {
    let quoted = |s: &str| zrzur_i18n::t_args("“{text}”", &[("text", arg(s.to_owned()))]);
    match winners {
        [] => tf(
            "The poll “{0}” ended with no votes.",
            &[arg(question.to_owned())],
        ),
        [one] => {
            let total = tf(
                "{0, plural, one {# vote} other {# votes}}",
                &[(total as u64).into()],
            );
            tf(
                "The poll “{0}” ended: “{1}” won with {2} of {3}.",
                &[
                    arg(question.to_owned()),
                    arg(one.clone()),
                    (votes as u64).into(),
                    arg(total),
                ],
            )
        }
        many => {
            // the reader's own "and" (Intl.ListFormat conjunction)
            let items: Vec<String> = many.iter().map(|w| quoted(w)).collect();
            tf(
                "The poll “{0}” ended in a tie: {1}.",
                &[arg(question.to_owned()), arg(list_and(&items))],
            )
        }
    }
}

/// `Intl.ListFormat(locale, { type: "conjunction" })` for the seven languages.
fn list_and(items: &[String]) -> String {
    use zrzur_i18n::Locale as L;
    let (pair, last, sep) = match zrzur_i18n::locale() {
        L::Ar => (" و", " و", "، "),
        L::De => (" und ", " und ", ", "),
        L::Fr => (" et ", " et ", ", "),
        L::Es => (" y ", " y ", ", "),
        L::Ru => (" и ", " и ", ", "),
        L::ZhHans => ("和", "和", "、"),
        _ => (" and ", ", and ", ", "),
    };
    match items {
        [] => String::new(),
        [a] => a.clone(),
        [a, b] => format!("{a}{pair}{b}"),
        _ => {
            let (end, head) = items.split_last().expect("3+");
            format!("{}{last}{end}", head.join(sep))
        }
    }
}

/// The message's words, with the people as mention pills.
fn words(
    s: &AppState,
    m: &v0::SystemMessage,
    is_server: bool,
    p: &Palette,
) -> (String, Vec<(Range<usize>, HighlightStyle)>) {
    use v0::SystemMessage as S;
    let server = s.current_server();
    let n = |id: &str| crate::ui::people::name_in(&s.store, id, server);
    let me = s.store.me.clone().unwrap_or_default();
    let r = |msg: &str, names: &[String]| rich(&t(msg), names, p);
    // `RenderAnchor` of a link inside the app: the channel it points to
    let here = || {
        format!(
            "#{}",
            crate::ui::chat::channel_name(s, s.current_channel().as_deref().unwrap_or(""))
        )
    };
    match m {
        S::UserAdded { id, by } if s.store.users.get(id).is_some_and(|u| u.bot.is_some()) => {
            r("<0/> added the bot <1/>", &[n(by), n(id)])
        }
        S::UserAdded { id, by } => r("<0/> has been added by <1/>", &[n(id), n(by)]),
        S::UserLeft { id } if !is_server => r("<0/> left the group", &[n(id)]),
        S::UserRemove { id, by } => r("<0/> has been removed by <1/>", &[n(id), n(by)]),
        S::UserKicked { id } => r("<0/> has been kicked from the server", &[n(id)]),
        S::UserBanned { id } => r("<0/> has been banned from the server", &[n(id)]),
        S::UserJoined { id } => r("<0/> joined the server", &[n(id)]),
        S::UserLeft { id } => r("<0/> left the server", &[n(id)]),
        S::ChannelRenamed { name, by } => rich(
            &tf(
                "<0/> updated the group name to <1>{0}</1>",
                &[arg(name.clone())],
            ),
            &[n(by)],
            p,
        ),
        S::ChannelDescriptionChanged { by } => r("<0/> updated the group description", &[n(by)]),
        S::ChannelIconChanged { by } => r("<0/> updated the group icon ", &[n(by)]),
        S::ChannelOwnershipChanged { from, to } => r(
            "<0/> transferred group ownership to <1/>",
            &[n(from), n(to)],
        ),
        S::MessagePinned { by, .. } => r("<0/> pinned <1/>", &[n(by), here()]),
        S::MessageUnpinned { by, .. } => r("<0/> unpinned <1/>", &[n(by), here()]),
        S::AutoModAlert {
            user,
            rule,
            channel,
            content,
        } => {
            let chan = format!("#{}", crate::ui::chat::channel_name(s, channel));
            let (mut text, marks) = rich(
                &tf("AutoMod flagged <0/> in <1/> ({0}):", &[arg(rule.clone())]),
                &[n(user), chan],
                p,
            );
            text.push(' ');
            text.push_str(&zrzur_i18n::t_args(
                "“{text}”",
                &[("text", arg(content.clone()))],
            ));
            (text, marks)
        }
        S::PollEnded {
            question,
            winners,
            votes,
            total,
            ..
        } => (poll_ended_text(question, winners, *votes, *total), vec![]),
        S::EventStarted { title, .. } => rich(
            &tf("The event <0>{0}</0> has started.", &[arg(title.clone())]),
            &[],
            p,
        ),
        S::CallStarted {
            by, missed: true, ..
        } if *by == me => (t("Nobody answered your call").into_owned(), vec![]),
        S::CallStarted {
            by, missed: true, ..
        } => r("Missed call from <0/>", &[n(by)]),
        S::CallStarted {
            by,
            finished_at: Some(_),
            ..
        } => r("<0/> started a call that lasted ", &[n(by)]),
        S::CallStarted { by, .. } => r("<0/> started a call", &[n(by)]),
        S::Text { content } => (content.clone(), vec![]),
        // (lane pagesx) `TournamentSystemMessage`
        _ => crate::ui::pages::tournament_system::words(m, p).unwrap_or_default(),
    }
}

/// How long a finished call was: from its message to its end
fn call_length(id: &str, end: &impl serde::Serialize) -> Option<String> {
    let end = serde_json::to_value(end).ok()?;
    let end = chrono::DateTime::parse_from_rfc3339(end.as_str()?).ok()?;
    let secs = (end.timestamp_millis() - crate::ui::time::ulid_ms(id)).max(0) / 1000;
    Some(crate::ui::voice::dm_call::call_duration(secs as u64))
}

/// The whole row of a system message (the web's compact `Message` with
/// `SystemMessageIcon` in the info column, the text after it).
pub fn row(
    state: &Entity<AppState>,
    channel: &str,
    id: &str,
    p: &Palette,
    cx: &App,
) -> Option<AnyElement> {
    let s = state.read(cx);
    let m = s
        .store
        .messages
        .get(channel)
        .and_then(|l| l.by_id.get(id))?;
    let sm = m.system.clone()?;
    let is_server = s.current_server().is_some();
    let rtl = is_rtl();
    let content: AnyElement = match &sm {
        v0::SystemMessage::RaidAlert { joins, minutes } => {
            raid_alert(state, channel, id, *joins, *minutes, p, cx)
        }
        _ => {
            let (mut text, marks) = words(s, &sm, is_server, p);
            // "… started a call that lasted " ends with how long, as on the web
            if let v0::SystemMessage::CallStarted {
                finished_at: Some(end),
                missed: false,
                ..
            } = &sm
                && let Some(length) = call_length(id, end)
            {
                text.push_str(&length);
            }
            BidiText::new(
                SharedString::from(format!("sys:{id}")),
                SharedString::from(text),
            )
            .highlights(marks)
            // on the interface's side, whatever word comes first (Maher 2026-12-18)
            .align(Some(if rtl {
                zrzur_bidi::Direction::Rtl
            } else {
                zrzur_bidi::Direction::Ltr
            }))
            .into_any_element()
        }
    };
    Some(
        crate::ui::kit::hrow()
            .w_full()
            .min_h(px(24.))
            .py(px(2.))
            .gap(px(8.))
            .items_center()
            .when(!rtl, |d| d.border_l(px(2.)))
            .when(rtl, |d| d.border_r(px(2.)))
            .border_color(gpui::transparent_black())
            .hover(|d| d.bg(tokens::message_hover()))
            .text_size(px(16.))
            .line_height(px(22.))
            .text_color(p.fg_primary)
            .child(system_icon(id, &sm, is_server, p))
            .child(
                div()
                    .id(SharedString::from(format!("sys-body:{id}")))
                    .flex_1()
                    .min_w_0()
                    .min_h(px(20.))
                    .child(content)
                    .when_some(
                        // (lane pagesx) a tournament message opens its tournament, or its match
                        crate::ui::pages::tournament_system::target(&sm)
                            .zip(s.current_server().map(str::to_owned)),
                        |d, ((tid, mid), server)| {
                            let st = state.clone();
                            d.cursor_pointer().on_click(move |_, _, cx| {
                                let mut path = vec![tid.clone()];
                                if let Some(m) = &mid {
                                    path.push("matches".into());
                                    path.push(m.clone());
                                }
                                st.update(cx, |s, cx| {
                                    s.navigate(
                                        crate::state::Route::ServerTournaments {
                                            server: server.clone(),
                                            path,
                                        },
                                        cx,
                                    )
                                });
                            })
                        },
                    ),
            )
            .into_any_element(),
    )
}

// ------------------------------------------------------------ raid alert

#[derive(Clone, PartialEq)]
enum RaidState {
    Open,
    Pending,
    Paused,
    Ignored,
}

#[derive(Default)]
struct Raids(HashMap<String, (RaidState, Option<String>)>);
impl gpui::Global for Raids {}

fn raid(cx: &App, id: &str) -> (RaidState, Option<String>) {
    cx.try_global::<Raids>()
        .and_then(|r| r.0.get(id).cloned())
        .unwrap_or((RaidState::Open, None))
}

fn set_raid(cx: &mut App, id: &str, v: (RaidState, Option<String>)) {
    if !cx.has_global::<Raids>() {
        cx.set_global(Raids::default());
    }
    cx.global_mut::<Raids>().0.insert(id.to_owned(), v);
    cx.refresh_windows();
}

/// `RaidAlert.tsx`: the warning, then "Ignore" / "Pause invites" for people
/// who can manage the server, "Invites are paused for 1 hour." once done.
pub fn raid_alert(
    state: &Entity<AppState>,
    channel: &str,
    id: &str,
    joins: u32,
    minutes: u32,
    p: &Palette,
    cx: &App,
) -> AnyElement {
    let s = state.read(cx);
    let server = s.current_server().map(str::to_owned);
    let can_act = server.is_some() && can(&s.store, channel, Permission::ManageServer);
    let (st, error) = raid(cx, id);
    let _rtl = is_rtl();
    let text = tf(
        "{0} people joined within {1} min. This can be a raid.",
        &[(joins as u64).into(), (minutes as u64).into()],
    );
    let actions: Option<AnyElement> = (can_act && st != RaidState::Ignored).then(|| {
        if st == RaidState::Paused {
            return div()
                .child(t("Invites are paused for 1 hour.").into_owned())
                .into_any_element();
        }
        let pending = st == RaidState::Pending;
        let (id1, id2) = (id.to_owned(), id.to_owned());
        let (state2, server) = (state.clone(), server.clone().unwrap_or_default());
        crate::ui::kit::hrow()
            .gap(px(8.))
            .child(
                Button::new(SharedString::from(format!("raid-ignore:{id}")))
                    .label(t("Ignore").into_owned())
                    .variant(ButtonVariant::Text)
                    .size(ButtonSize::Sm)
                    .disabled(pending)
                    .on_click(move |_, _, cx| set_raid(cx, &id1, (RaidState::Ignored, None))),
            )
            .child(
                Button::new(SharedString::from(format!("raid-pause:{id}")))
                    .label(t("Pause invites").into_owned())
                    .size(ButtonSize::Sm)
                    .disabled(pending)
                    .on_click(move |_, _, cx| {
                        set_raid(cx, &id2, (RaidState::Pending, None));
                        let (id3, sv) = (id2.clone(), server.clone());
                        super::call(
                            &state2,
                            cx,
                            move |api| async move {
                                api.pause_server(&sv, &serde_json::json!({ "invites_hours": 1 }))
                                    .await
                            },
                            move |r, cx| match r {
                                Ok(_) => set_raid(cx, &id3, (RaidState::Paused, None)),
                                Err(e) => set_raid(cx, &id3, (RaidState::Open, Some(e))),
                            },
                        );
                    }),
            )
            .into_any_element()
    });
    crate::ui::kit::hrow()
        .flex_wrap()
        .items_center()
        .gap(px(8.))
        .text_color(p.warning)
        .child(div().child(text))
        .children(actions)
        .children(error.map(|e| div().text_color(p.error).child(e)))
        .into_any_element()
}

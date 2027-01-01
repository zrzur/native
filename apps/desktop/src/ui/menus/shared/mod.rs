//! The parts several menus share (`components/app/menus/shared/*`).
//!
//! | web | here |
//! |---|---|
//! | `NotificationContextMenu.tsx` | [`notification_entries`] |
//! | `SuppressMentionsMenuItems.tsx` | [`suppress_entries`] |
//! | `PinContextMenuButton.tsx` | [`pin_entry`] |
//! | `SelectMessagesMenuItem.tsx` | [`select_messages_entry`] |
//! | `AppsSubMenu.tsx` | [`apps`] |
//! | `QuickRow.tsx` | [`quick_row`] (phone sheet only; the desktop never shows it) |

pub mod apps;

use std::rc::Rc;

use gpui::{
    App, Entity, FontWeight, InteractiveElement as _, IntoElement, ParentElement, SharedString,
    Styled, div, px,
};
use gpui_component::v_flex;
use zrzur_core::models as v0;
use zrzur_i18n::t;

use super::prefs::{self, Mute, Suppress};
use super::{Entry, Item, icons, look};
use crate::state::AppState;

pub use apps::apps_entries;

/// The six mute lengths of the mute submenus, minutes (`None`: until turned back on).
pub fn mute_lengths() -> [(Option<i64>, SharedString); 6] {
    [
        (Some(15), t("For 15 minutes").into_owned().into()),
        (Some(60), t("For 1 hour").into_owned().into()),
        (Some(180), t("For 3 hours").into_owned().into()),
        (Some(480), t("For 8 hours").into_owned().into()),
        (Some(1440), t("For 24 hours").into_owned().into()),
        (None, t("Until I turn it back on").into_owned().into()),
    ]
}

/// `<Time format="datetime">`: `DD/MM/YYYY` and the time.
pub fn datetime(ms: i64) -> String {
    use chrono::{Local, TimeZone};
    match Local.timestamp_millis_opt(ms).single() {
        Some(t) => t.format("%d/%m/%Y %H:%M").to_string(),
        None => String::new(),
    }
}

/// "Muted until <time>"
pub fn muted_until(mute: &Mute) -> Option<SharedString> {
    mute.until
        .map(|u| t("Muted until <0/>").replace("<0/>", &datetime(u)).into())
}

fn radio(on: bool) -> &'static str {
    if on {
        "radio_button_checked"
    } else {
        "radio_button_unchecked"
    }
}

/// `NotificationContextMenu`: mute (with its lengths) or unmute, and the
/// notification level, for a channel.
pub fn notification_entries(
    state: &Entity<AppState>,
    channel: &v0::Channel,
    cx: &App,
) -> Vec<Entry> {
    let id = channel.id().to_owned();
    let server_id = prefs::server_of(channel).map(str::to_owned);
    // a person or a group is no channel to the one who reads it
    let talk = server_id.is_none();
    let is_thread = matches!(
        channel,
        v0::Channel::TextChannel {
            thread: Some(_),
            ..
        }
    );
    let s = state.read(cx);
    let is_post = is_thread
        && crate::ui::channel_glyph::parent(s, &id)
            .and_then(|p| s.store.channels.get(&p))
            .is_some_and(|p| matches!(p, v0::Channel::TextChannel { forum: Some(_), .. }));
    let mut out = Vec::new();

    match prefs::channel_mute(cx, &id) {
        Some(mute) => {
            let (st, c) = (state.clone(), id.clone());
            let mut item = Item::new(
                "unmute-channel",
                match (talk, is_post, is_thread) {
                    (true, ..) => t("Unmute conversation"),
                    (_, true, _) => t("Unmute post"),
                    (_, _, true) => t("Unmute thread"),
                    _ => t("Unmute channel"),
                }
                .into_owned(),
            )
            .icon("bell-ringing")
            .on(move |_, cx| prefs::set_channel_mute(&st, &c, None, cx));
            if let Some(s) = muted_until(&mute) {
                item = item.sub(s);
            }
            out.push(item.into());
        }
        None => {
            let (st, c) = (state.clone(), id.clone());
            let row = Item::new(
                "mute-channel",
                match (talk, is_post, is_thread) {
                    (true, ..) => t("Mute conversation"),
                    (_, true, _) => t("Mute post"),
                    (_, _, true) => t("Mute thread"),
                    _ => t("Mute channel"),
                }
                .into_owned(),
            )
            .icon("bell-slash")
            .on(move |_, cx| prefs::set_channel_mute(&st, &c, Some(Mute::default()), cx));
            let children = mute_lengths()
                .into_iter()
                .enumerate()
                .map(|(i, (min, label))| {
                    let (st, c) = (state.clone(), id.clone());
                    Item::new(SharedString::from(format!("mute-{i}")), label)
                        .on(move |_, cx| {
                            let until = min.map(|m| prefs::now_ms() + m * 60_000);
                            prefs::set_channel_mute(&st, &c, Some(Mute { until }), cx)
                        })
                        .into()
                })
                .collect();
            out.push(Entry::Sub(row, children));
        }
    }

    let own = prefs::channel_level(cx, &id);
    let server = server_id
        .as_ref()
        .and_then(|s| state.read(cx).store.servers.get(s).cloned());
    let default_label = if server.is_some() {
        t("Server default")
    } else {
        t("Default")
    };
    let computed = match &server {
        Some(sv) => prefs::compute_for_server(cx, sv),
        None => "all".into(),
    };
    let computed_label = match computed.as_str() {
        "all" => t("All messages"),
        "mention" => t("Mentions only"),
        _ => t("None"),
    };
    let level = |key: &'static str,
                 value: Option<&'static str>,
                 label: SharedString,
                 icon: Option<&'static str>| {
        let (st, c) = (state.clone(), id.clone());
        let mut item = Item::new(key, label)
            .action(radio(own.as_deref() == value))
            .on(move |_, cx| prefs::set_channel_level(&st, &c, value, cx));
        if let Some(i) = icon {
            item = item.icon(i);
        }
        Entry::Item(item)
    };
    let mut children = vec![
        match level(
            "level-default",
            None,
            default_label.into_owned().into(),
            None,
        ) {
            Entry::Item(i) => Entry::Item(i.sub(computed_label.into_owned())),
            e => e,
        },
        level(
            "level-all",
            Some("all"),
            t("All messages").into_owned().into(),
            Some("notifications_active"),
        ),
        level(
            "level-mention",
            Some("mention"),
            t("Mentions only").into_owned().into(),
            Some("alternate_email"),
        ),
        level(
            "level-none",
            Some("none"),
            t("None").into_owned().into(),
            Some("notifications_off"),
        ),
    ];
    if server_id.is_some() {
        children.push(Entry::Divider);
        children.extend(suppress_entries(state, &id, server_id.as_deref(), cx));
    }
    out.push(Entry::Sub(
        Item::new("notifications", t("Notifications").into_owned()).icon("notification_settings"),
        children,
    ));
    out
}

/// `SuppressMentionsMenuItems` for a server (`channel_server: None`) or a
/// channel of `channel_server` (a channel inherits its server).
pub fn suppress_entries(
    state: &Entity<AppState>,
    target: &str,
    channel_server: Option<&str>,
    cx: &App,
) -> Vec<Entry> {
    let item = |kind: Suppress, key: &'static str, label: SharedString| {
        let on = match channel_server {
            Some(server) => prefs::is_suppressed(cx, kind, target, Some(server)),
            None => prefs::get_suppress(cx, kind, target).unwrap_or(false),
        };
        let (st, id) = (state.clone(), target.to_owned());
        Entry::Item(
            Item::new(key, label)
                .action(if on {
                    "check_box"
                } else {
                    "check_box_outline_blank"
                })
                .on(move |_, cx| prefs::set_suppress(&st, kind, &id, Some(!on), cx)),
        )
    };
    vec![
        item(
            Suppress::Everyone,
            "suppress-everyone",
            t("Suppress @everyone and @here").into_owned().into(),
        ),
        item(
            Suppress::Roles,
            "suppress-roles",
            t("Suppress role mentions").into_owned().into(),
        ),
    ]
}

/// `PinContextMenuButton`: "Pin to top" / "Unpin" for a conversation or channel.
pub fn pin_entry(state: &Entity<AppState>, channel: &str, cx: &App) -> Entry {
    let pinned = prefs::is_pinned(cx, channel);
    let (st, c) = (state.clone(), channel.to_owned());
    Item::new(
        "pin-toggle",
        if pinned { t("Unpin") } else { t("Pin to top") }.into_owned(),
    )
    .icon("push_pin")
    .on(move |_window, cx| {
        if !prefs::toggle_pin(&st, &c, cx) {
            let text = zrzur_i18n::t_args(
                "You can pin up to {PINS_MAX} chats and channels. Unpin one first.",
                &[("PINS_MAX", zrzur_i18n::Arg::Int(prefs::PINS_MAX as i64))],
            );
            // (lane motion) the app's one toast
            crate::ui::kit::snackbar::notify(text, cx);
        }
    })
    .into()
}

/// `SelectMessagesMenuItem`: for moderators in a server text channel, start
/// selecting messages with this one. The selection itself belongs to the
/// chat view: it registers [`set_select_handler`].
pub fn select_messages_entry(
    state: &Entity<AppState>,
    channel: &str,
    message: &str,
    cx: &App,
) -> Option<Entry> {
    let s = state.read(cx);
    let c = s.store.channels.get(channel)?;
    if !matches!(c, v0::Channel::TextChannel { .. }) {
        return None;
    }
    if !zrzur_core::permissions::can(
        &s.store,
        channel,
        zrzur_core::permissions::Permission::ManageMessages,
    ) {
        return None;
    }
    let handler = cx.try_global::<SelectHandler>()?;
    if (handler.selecting)(channel, cx) {
        return None;
    }
    let start = handler.start.clone();
    let (c, m) = (channel.to_owned(), message.to_owned());
    Some(
        Item::new("select-messages", t("Select messages").into_owned())
            .icon("check-square")
            .on(move |w, cx| start(&c, &m, w, cx))
            .into(),
    )
}

/// The chat view's message selection (`isSelecting`, `startSelection`).
pub struct SelectHandler {
    pub selecting: Rc<dyn Fn(&str, &App) -> bool>,
    pub start: Rc<dyn Fn(&str, &str, &mut gpui::Window, &mut App)>,
}
impl gpui::Global for SelectHandler {}

/// Lets the chat view offer "Select messages" in the message menu.
pub fn set_select_handler(
    cx: &mut App,
    selecting: impl Fn(&str, &App) -> bool + 'static,
    start: impl Fn(&str, &str, &mut gpui::Window, &mut App) + 'static,
) {
    cx.set_global(SelectHandler {
        selecting: Rc::new(selecting),
        start: Rc::new(start),
    });
}

/// `QuickRow` / `QuickAction` (the phone sheet's row of large buttons).
pub fn quick_row(actions: Vec<(&'static str, SharedString, bool)>) -> gpui::Div {
    crate::ui::kit::hrow()
        .gap(px(8.))
        .children(actions.into_iter().map(|(icon, label, danger)| {
            let color = if danger {
                look::danger()
            } else {
                look::fg_primary()
            };
            v_flex()
                .flex_1()
                .min_w_0()
                .min_h(px(64.))
                .items_center()
                .justify_center()
                .gap(px(6.))
                .py(px(8.))
                .px(px(2.))
                .rounded(px(14.))
                .bg(look::fg_primary().opacity(0.05))
                .text_size(px(12.))
                .line_height(px(16.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(color)
                .child(icons::icon(icon, 22., color))
                .child(div().max_w_full().truncate().child(label))
                .into_any_element()
        }))
}

// ------------------------------------------------------------- voice volume

thread_local! {
    /// `getUserMuted`: people muted for me, with the volume to go back to
    static MUTED_FOR_ME: std::cell::RefCell<std::collections::HashMap<String, f32>> = Default::default();
}

/// The person's volume for me (0 when muted for me).
pub fn user_volume(user: &str, cx: &App) -> f32 {
    crate::voice::get(cx)
        .map(|v| v.read(cx).volume(user))
        .unwrap_or(1.)
}

/// `getUserMuted`
pub fn user_muted(user: &str) -> bool {
    MUTED_FOR_ME.with(|m| m.borrow().contains_key(user))
}

/// `setUserMuted`: muting keeps the volume to come back to.
pub fn set_user_muted(user: &str, muted: bool, cx: &mut App) {
    if muted {
        let before = user_volume(user, cx);
        MUTED_FOR_ME.with(|m| {
            m.borrow_mut()
                .insert(user.to_owned(), if before > 0. { before } else { 1. })
        });
        crate::voice::set_volume(user, 0., cx);
    } else {
        let back = MUTED_FOR_ME
            .with(|m| m.borrow_mut().remove(user))
            .unwrap_or(1.);
        crate::voice::set_volume(user, back, cx);
    }
}

/// `setUserVolume`: moving the slider ends a mute.
pub fn set_user_volume(user: &str, volume: f32, cx: &mut App) {
    MUTED_FOR_ME.with(|m| m.borrow_mut().remove(user));
    crate::voice::set_volume(user, volume, cx);
}

/// `getScreenShareVolume`
pub fn stream_volume(user: &str, cx: &App) -> f32 {
    crate::voice::get(cx)
        .map(|v| v.read(cx).volume(&zrzur_voice::screen_audio_key(user)))
        .unwrap_or(1.)
}

/// `getScreenShareMuted`
pub fn stream_muted(user: &str, cx: &App) -> bool {
    crate::voice::get(cx).is_some_and(|v| v.read(cx).stream_muted.contains(user))
}

/// `setScreenShareVolume`
pub fn set_stream_volume(user: &str, volume: f32, cx: &mut App) {
    crate::voice::set_volume(&zrzur_voice::screen_audio_key(user), volume, cx);
}

/// The most a person's volume goes up to, as the web's slider (300 %).
pub const VOLUME_MAX: f32 = 3.;

/// A volume slider row (`z-voice-volume` / the user menu's Volume row): its
/// label with the percentage, and the slider. The slider's state is made
/// the first time the row is drawn and kept while the menu is open.
pub fn volume_entry(
    id: &'static str,
    owner: &str,
    label: SharedString,
    get: impl Fn(&App) -> f32 + 'static,
    set: impl Fn(f32, &mut App) + 'static,
) -> Entry {
    use gpui::{AppContext as _, Context};
    use gpui_component::slider::{Slider, SliderEvent, SliderState};
    // The menu is built again on every draw (`build` in the host): a slider
    // made here each time was a new one every frame, so a drag never
    // reached it (Maher 2026-12-20: "the volume cannot be moved"). Its state
    // is kept per menu row and person, and follows changes made elsewhere
    // (mute for me) while it is not being dragged.
    thread_local! {
        static SLIDERS: std::cell::RefCell<std::collections::HashMap<String, (Entity<SliderState>, gpui::Subscription)>> = Default::default();
    }
    let key = format!("{id}:{owner}");
    let set = Rc::new(set);
    Entry::Custom(Rc::new(move |window, cx| {
        let value = get(cx);
        let state = SLIDERS.with(|m| m.borrow().get(&key).map(|(s, _)| s.clone()));
        let state = match state {
            Some(state) => {
                let shown = state.read(cx).value().start();
                if (shown - value).abs() > 0.001 && !state.read(cx).is_dragging() {
                    state.update(cx, |s, cx| s.set_value(value, window, cx));
                }
                state
            }
            None => {
                let state = cx.new(|_: &mut Context<SliderState>| {
                    SliderState::new()
                        .min(0.)
                        .max(VOLUME_MAX)
                        .step(0.01)
                        .default_value(value)
                });
                let set = set.clone();
                let sub = cx.subscribe(&state, move |_, ev: &SliderEvent, cx| {
                    if let SliderEvent::Change(v) = ev {
                        set(v.start(), cx);
                        super::refresh(cx);
                    }
                });
                SLIDERS.with(|m| {
                    let mut m = m.borrow_mut();
                    // a few people's rows at most: start again past 64
                    if m.len() > 64 {
                        m.clear();
                    }
                    m.insert(key.clone(), (state.clone(), sub));
                });
                state
            }
        };
        let pct = format!("{} %", (value * 100.).round() as i32);
        v_flex()
            .id(id)
            .gap(px(6.))
            .px(px(10.))
            .py(px(8.))
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                crate::ui::kit::hrow()
                    .justify_between()
                    .text_size(px(12.))
                    .line_height(px(16.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(look::fg_secondary())
                    .child(label.clone())
                    .child(div().text_color(look::fg_primary()).child(pct)),
            )
            .child(Slider::new(&state).accessibility_label(label.clone()))
            .into_any_element()
    }))
}

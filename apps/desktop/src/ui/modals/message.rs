//! Message dialogs (lane dlgmsg), ported from `components/modal/modals`:
//!
//! | web                       | here                          |
//! |---------------------------|-------------------------------|
//! | `DeleteMessage.tsx`       | [`open_delete_message`]       |
//! | `PinMessage.tsx`          | [`open_pin_message`]          |
//! | `RemoveLinkPreviews.tsx`  | [`open_remove_link_previews`] |
//! | `RemindMessage.tsx` (+ `saved/savedModel.ts`) | [`open_remind_message`] |
//! | `ForwardMessage.tsx` (+ `forwardTargets.ts`)  | [`open_forward_message`] |

use crate::ui::side::Side as _;
use chrono::{DateTime, Local, TimeZone, Timelike};
use gpui::{
    AnyElement, App, AppContext, Context, Entity, FontWeight, InteractiveElement, IntoElement,
    ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Subscription, Window,
    div, prelude::FluentBuilder, px,
};
use gpui_component::{
    Icon, WindowExt as _,
    input::{InputEvent, InputState},
    v_flex,
};
use gpui_kit_assets::IconName as L;
use zrzur_core::models as v0;
use zrzur_i18n::{t, t_args};

use super::events::{DateFieldProps, DatePick};
use super::frame::{self, Action, ActionVariant, Frame, Size};
use super::schedule::{calendar, dayjs};
use crate::state::AppState;
use crate::ui::avatar::{avatar, user_avatar};
use crate::ui::settings::parts::{self, hrow};
use crate::ui::{arg, colors, tf};

// ------------------------------------------------------------ helpers

fn act<V: 'static>(
    view: &Entity<V>,
    f: fn(&mut V, &mut Window, &mut Context<V>),
) -> impl Fn(&mut Window, &mut App) + 'static {
    let view = view.downgrade();
    move |window, cx| {
        let _ = view.update(cx, |v, cx| f(v, window, cx));
    }
}

fn show_error(state: &Entity<AppState>, e: String, cx: &mut App) {
    state.update(cx, |s, cx| s.show_error(e, cx));
}

fn find_message(state: &AppState, channel: &str, id: &str) -> Option<v0::Message> {
    state
        .store
        .messages
        .get(channel)
        .and_then(|c| c.by_id.get(id))
        .or_else(|| state.store.messages.values().find_map(|c| c.by_id.get(id)))
        .cloned()
}

/// The words of a message without formatting (`markdownToText`).
fn plain(content: &str) -> String {
    zrzur_markdown::parse(content).plain_text()
}

/// The author's name as a message shows it (masquerade, webhook, person).
fn author_name(state: &AppState, m: &v0::Message, server: Option<&str>) -> String {
    crate::ui::people::message_name(&state.store, m, server)
}

fn server_of(state: &AppState, channel: &str) -> Option<String> {
    match state.store.channels.get(channel) {
        Some(v0::Channel::TextChannel { server, .. }) => Some(server.clone()),
        _ => None,
    }
}

// ---------------------------------------------------- DeleteMessage.tsx

/// "Delete message": the question and the message in a box of its own.
pub fn open_delete_message(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    channel: &str,
    message: &str,
) -> Entity<DeleteMessage> {
    let view = cx.new(|_| DeleteMessage {
        state: state.clone(),
        channel: channel.into(),
        message: message.into(),
        busy: false,
    });
    frame::open(window, cx, Size::Md, false, view.clone());
    super::dev_view(cx, &view, DeleteMessage::dev);
    view
}

pub struct DeleteMessage {
    state: Entity<AppState>,
    channel: String,
    message: String,
    busy: bool,
}

impl DeleteMessage {
    /// `ok`
    pub fn dev(&mut self, cmd: &str, _arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        if cmd == "ok" {
            self.delete(window, cx);
        }
    }

    fn delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        cx.notify();
        let (channel, message) = (self.channel.clone(), self.message.clone());
        super::call(
            &self.state,
            window,
            cx,
            move |api| async move { api.delete_message(&channel, &message).await },
            |this: &mut Self, r, window, cx| {
                this.busy = false;
                match r {
                    Ok(()) => window.close_dialog(cx),
                    Err(e) => show_error(&this.state, e, cx),
                }
                cx.notify();
            },
        );
    }

    /// `MessagePreview` + `Fade`: the message (avatar, name, time, words)
    /// in a box, at most 220 high.
    fn preview(&self, cx: &App) -> Option<AnyElement> {
        let p = colors(cx);
        let s = self.state.read(cx);
        let m = find_message(s, &self.channel, &self.message)?;
        let server = server_of(s, &self.channel);
        let name = author_name(s, &m, server.as_deref());
        // `Message.avatarURL` (an outside masquerade picture only through the proxy)
        let url = crate::ui::avatar::message_avatar(s, &m, server.as_deref());
        let words = m.content.as_deref().map(plain).unwrap_or_default();
        let files = m.attachments.as_ref().map(|a| a.len()).unwrap_or(0);
        Some(
            div()
                .w_full()
                .mt(px(12.))
                .py(px(6.))
                .pr(px(12.))
                .rounded(px(frame::BOX_RADIUS))
                .border_1()
                .border_color(frame::box_border())
                .bg(frame::box_bg())
                .child(
                    hrow()
                        .max_h(px(220.))
                        .overflow_hidden()
                        .items_start()
                        .gap(px(16.))
                        .pl(px(16.))
                        .py(px(2.))
                        .child(crate::ui::profile::worn::around_author(
                            s,
                            &m,
                            40.,
                            "message-dialog",
                            avatar(url, 40., &p, None).into_any_element(),
                            cx,
                        ))
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .child(
                                    hrow()
                                        .gap(px(8.))
                                        .items_center()
                                        .child(crate::ui::profile::name_style::name_in_look(
                                            name,
                                            crate::ui::profile::name_style::author_look(
                                                s,
                                                server.as_deref(),
                                                &m,
                                            ),
                                            15.,
                                            20.,
                                            FontWeight::SEMIBOLD,
                                            p.fg_primary,
                                        ))
                                        .child(
                                            div()
                                                .text_size(px(12.))
                                                .text_color(p.fg_muted)
                                                .child(crate::ui::chat::calendar_time(&m.id)),
                                        ),
                                )
                                .when(!words.is_empty(), |d| {
                                    d.child(
                                        div()
                                            .text_size(px(15.))
                                            .line_height(px(22.))
                                            .text_color(p.fg_primary)
                                            .child(words),
                                    )
                                })
                                .when(files > 0, |d| {
                                    d.child(
                                        hrow()
                                            .gap(px(6.))
                                            .items_center()
                                            .text_size(px(13.))
                                            .text_color(p.fg_muted)
                                            .child(Icon::new(L::File).size(px(14.)))
                                            .child(files.to_string()),
                                    )
                                }),
                        ),
                )
                .into_any_element(),
        )
    }
}

impl Render for DeleteMessage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let me = cx.entity();
        Frame::new("delete-message")
            .danger()
            .title(t("Delete message").into_owned())
            .disabled(self.busy)
            .description(t("Are you sure you want to delete this?").into_owned())
            .children(self.preview(cx))
            .action(Action::cancel())
            .action(
                Action::new(t("Delete").into_owned())
                    .icon(L::Trash)
                    .variant(ActionVariant::Destructive)
                    .on_click(act(&me, Self::delete)),
            )
    }
}

// ------------------------------------------------------- PinMessage.tsx

/// "Pin message" / "Unpin message".
pub fn open_pin_message(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    channel: &str,
    message: &str,
) -> Entity<PinMessage> {
    let pinned = find_message(state.read(cx), channel, message)
        .and_then(|m| m.pinned)
        .unwrap_or(false);
    let view = cx.new(|_| PinMessage {
        state: state.clone(),
        channel: channel.into(),
        message: message.into(),
        pinned,
        busy: false,
    });
    frame::open(window, cx, Size::Md, false, view.clone());
    super::dev_view(cx, &view, PinMessage::dev);
    view
}

pub struct PinMessage {
    state: Entity<AppState>,
    channel: String,
    message: String,
    pinned: bool,
    busy: bool,
}

impl PinMessage {
    /// `ok`
    pub fn dev(&mut self, cmd: &str, _arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        if cmd == "ok" {
            self.toggle(window, cx);
        }
    }

    fn toggle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        cx.notify();
        let (channel, message, pinned) = (self.channel.clone(), self.message.clone(), self.pinned);
        super::call(
            &self.state,
            window,
            cx,
            move |api| async move {
                if pinned {
                    api.unpin(&channel, &message).await
                } else {
                    api.pin(&channel, &message).await
                }
            },
            |this: &mut Self, r, window, cx| {
                this.busy = false;
                match r {
                    Ok(()) => window.close_dialog(cx),
                    Err(e) => show_error(&this.state, e, cx),
                }
                cx.notify();
            },
        );
    }
}

impl Render for PinMessage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let me = cx.entity();
        let (title, body, ok) = if self.pinned {
            (
                t("Unpin message"),
                t("Are you sure you want to unpin this message?"),
                t("Unpin"),
            )
        } else {
            (
                t("Pin message"),
                t("Are you sure you want to pin this message?"),
                t("Pin"),
            )
        };
        Frame::new("pin-message")
            .title(title.into_owned())
            .disabled(self.busy)
            .description(body.into_owned())
            .action(Action::cancel())
            .action(Action::new(ok.into_owned()).on_click(act(&me, Self::toggle)))
    }
}

// ----------------------------------------------- RemoveLinkPreviews.tsx

/// "Remove link previews?" for everyone; the link stays.
pub fn open_remove_link_previews(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    channel: &str,
    message: &str,
) -> Entity<RemoveLinkPreviews> {
    let view = cx.new(|_| RemoveLinkPreviews {
        state: state.clone(),
        channel: channel.into(),
        message: message.into(),
        busy: false,
    });
    frame::open(window, cx, Size::Sm, false, view.clone());
    super::dev_view(cx, &view, RemoveLinkPreviews::dev);
    view
}

pub struct RemoveLinkPreviews {
    state: Entity<AppState>,
    channel: String,
    message: String,
    busy: bool,
}

impl RemoveLinkPreviews {
    /// `ok`
    pub fn dev(&mut self, cmd: &str, _arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        if cmd == "ok" {
            self.remove(window, cx);
        }
    }

    fn remove(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        cx.notify();
        let (channel, message) = (self.channel.clone(), self.message.clone());
        super::call(
            &self.state,
            window,
            cx,
            move |api| async move { api.remove_embeds(&channel, &message).await },
            |this: &mut Self, r, window, cx| {
                this.busy = false;
                match r {
                    Ok(()) => window.close_dialog(cx),
                    Err(e) => show_error(&this.state, e, cx),
                }
                cx.notify();
            },
        );
    }
}

impl Render for RemoveLinkPreviews {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let me = cx.entity();
        let p = colors(cx);
        Frame::new("remove-link-previews")
            .danger()
            .title(t("Remove link previews?").into_owned())
            .disabled(self.busy)
            .description(t("The previews under this message will be removed for everyone. The link stays in the message.").into_owned())
            .child(
                div()
                    .text_size(px(13.))
                    .line_height(px(18.))
                    .text_color(p.fg_muted)
                    .child(crate::ui::dir_text::says(t("Hold Shift while you remove them to skip this question."))),
            )
            .action(Action::cancel())
            .action(Action::new(t("Remove previews").into_owned()).variant(ActionVariant::Destructive).on_click(act(&me, Self::remove)))
    }
}

// ---------------------------------------------------- RemindMessage.tsx

/// When "tonight" is
const TONIGHT_HOUR: u32 = 20;
/// When "tomorrow morning" is
const MORNING_HOUR: u32 = 9;
/// "Tonight" is offered until this long before it
const TONIGHT_LEAD_MS: i64 = 30 * 60_000;
/// Before this hour, "tomorrow morning" is the morning of the same day
const NIGHT_OWL_HOUR: u32 = 4;
/// Furthest ahead a reminder can be set
const MAX_DAYS_AHEAD: i64 = 366;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Preset {
    In20m,
    In1h,
    Tonight,
    Morning { same_day: bool },
}

fn at_hour(day: DateTime<Local>, hour: u32) -> DateTime<Local> {
    day.with_hour(hour)
        .and_then(|d| d.with_minute(0))
        .and_then(|d| d.with_second(0))
        .and_then(|d| d.with_nanosecond(0))
        .unwrap_or(day)
}

/// `presetTimes`: the ready-made times, on the device's own clock.
fn preset_times(now: DateTime<Local>) -> Vec<(Preset, DateTime<Local>)> {
    let mut list = vec![
        (Preset::In20m, now + chrono::Duration::minutes(20)),
        (Preset::In1h, now + chrono::Duration::minutes(60)),
    ];
    let tonight = at_hour(now, TONIGHT_HOUR);
    if (tonight - now).num_milliseconds() >= TONIGHT_LEAD_MS {
        list.push((Preset::Tonight, tonight));
    }
    let same_day = now.hour() < NIGHT_OWL_HOUR;
    let day = if same_day {
        now
    } else {
        now + chrono::Duration::days(1)
    };
    list.push((Preset::Morning { same_day }, at_hour(day, MORNING_HOUR)));
    list
}

/// `suggestedCustomTime`: the next half hour, an hour on.
fn suggested_custom_time(now: DateTime<Local>) -> DateTime<Local> {
    let at = now + chrono::Duration::minutes(60);
    let m = at.minute();
    let base = at
        .with_second(0)
        .and_then(|d| d.with_nanosecond(0))
        .unwrap_or(at);
    match m {
        0 => base,
        1..=30 => base.with_minute(30).unwrap_or(base),
        _ => base.with_minute(0).unwrap_or(base) + chrono::Duration::hours(1),
    }
}

/// `dueProblem`
fn due_problem(at: DateTime<Local>, now: DateTime<Local>) -> Option<String> {
    if at <= now {
        Some(t("Pick a time that is still ahead.").into_owned())
    } else if at > now + chrono::Duration::days(MAX_DAYS_AHEAD) {
        Some(t("Pick a time within the next year.").into_owned())
    } else {
        None
    }
}

/// "Remind me" on a message (or "Change the time" of a reminder: its id and
/// when it is due, in ms).
pub fn open_remind_message(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    channel: &str,
    message: &str,
    reminder: Option<(String, i64)>,
) -> Entity<RemindMessage> {
    let now = Local::now();
    let at = reminder
        .as_ref()
        .and_then(|(_, due)| Local.timestamp_millis_opt(*due).single())
        .unwrap_or_else(|| suggested_custom_time(now));
    // (lane functest) the web's `markdownToText`: mentions as @names (was the
    // raw `<@id>`), the rest of the text as written
    let words: String = find_message(state.read(cx), channel, message)
        .and_then(|m| m.content)
        .map(|c| zrzur_core::notify::markdown_to_text(&state.read(cx).store, &c))
        .unwrap_or_default()
        .chars()
        .take(140)
        .collect();
    let view = cx.new(|_| RemindMessage {
        state: state.clone(),
        message: message.into(),
        reminder: reminder.map(|r| r.0),
        words,
        presets: preset_times(now),
        now,
        custom: false,
        at,
        pick: DatePick::new(Some(at)),
        busy: false,
        error: None,
    });
    view.update(cx, |v, _| v.custom = v.reminder.is_some());
    frame::open(window, cx, Size::Md, false, view.clone());
    super::dev_view(cx, &view, RemindMessage::dev);
    view
}

pub struct RemindMessage {
    state: Entity<AppState>,
    message: String,
    reminder: Option<String>,
    words: String,
    presets: Vec<(Preset, DateTime<Local>)>,
    now: DateTime<Local>,
    custom: bool,
    at: DateTime<Local>,
    pick: DatePick,
    busy: bool,
    error: Option<String>,
}

impl RemindMessage {
    /// `preset <n>`, `custom`, `ok`
    pub fn dev(&mut self, cmd: &str, arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            "preset" => {
                if let Some((_, at)) = self.presets.get(arg.parse::<usize>().unwrap_or(0)).copied()
                {
                    self.set(at, window, cx);
                }
            }
            "custom" => self.custom = !self.custom,
            "ok" => self.set(self.at, window, cx),
            _ => {}
        }
        cx.notify();
    }

    fn set_at(&mut self, at: DateTime<Local>, _window: &mut Window, cx: &mut Context<Self>) {
        self.at = at;
        self.error = None;
        cx.notify();
    }

    fn set_custom(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.set(self.at, window, cx);
    }

    fn set(&mut self, at: DateTime<Local>, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        if let Some(problem) = due_problem(at, Local::now()) {
            self.error = Some(problem);
            cx.notify();
            return;
        }
        self.error = None;
        self.busy = true;
        cx.notify();
        let ms = at.timestamp_millis();
        let (message, reminder) = (self.message.clone(), self.reminder.clone());
        super::call(
            &self.state,
            window,
            cx,
            move |api| async move {
                match reminder {
                    Some(id) => api.move_reminder(&id, ms).await,
                    None => api.create_reminder(&message, ms).await,
                }
            },
            move |this: &mut Self, r, window, cx| {
                this.busy = false;
                match r {
                    Ok(_) => {
                        crate::ui::kit::snackbar::Snackbars::show(
                            crate::ui::kit::snackbar::SnackbarItem::new(tf(
                                "Reminder set for {0}.",
                                &[arg(calendar(ms))],
                            )),
                            cx,
                        );
                        window.close_dialog(cx);
                    }
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }

    /// the hour for today's times, the day as well for another day's
    fn shown(&self, at: DateTime<Local>) -> String {
        if at.date_naive() == self.now.date_naive() {
            dayjs(at, "LT")
        } else {
            dayjs(at, "ddd LT")
        }
    }
}

impl Render for RemindMessage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let me = cx.entity();
        let weak = me.downgrade();
        let p = colors(cx);
        let busy = self.busy;
        let (hover, active) = (p.card_hover, p.selected);
        let choice = |id: (&'static str, usize)| {
            hrow()
                .id(id)
                .w_full()
                .min_h(px(44.))
                .px(px(12.))
                .py(px(8.))
                .gap(px(12.))
                .items_center()
                .justify_between()
                .rounded(px(frame::BOX_RADIUS))
                .border_1()
                .border_color(frame::box_border())
                .bg(frame::box_bg())
                .text_size(px(15.))
                .text_color(p.fg_primary)
                .when(busy, |d| d.opacity(0.6))
                .when(!busy, |d| {
                    d.cursor_pointer()
                        .hover(move |d| d.bg(hover))
                        .active(move |d| d.bg(active))
                })
        };
        let mut fields = v_flex().w_full().gap(px(12.));
        if !self.words.is_empty() {
            fields = fields.child(
                div()
                    .quote_line(px(12.))
                    .border_color(parts::rgba(255, 255, 255, 0.12))
                    .text_size(px(14.))
                    .line_height(px(20.))
                    .text_color(p.fg_secondary)
                    .text_ellipsis()
                    .line_clamp(2)
                    .child(self.words.clone()),
            );
        }
        let mut choices = v_flex().w_full().gap(px(8.));
        for (i, (preset, at)) in self.presets.clone().into_iter().enumerate() {
            let name = match preset {
                Preset::In20m => t("In 20 minutes"),
                Preset::In1h => t("In 1 hour"),
                Preset::Tonight => t("Tonight"),
                Preset::Morning { same_day: true } => t("This morning"),
                Preset::Morning { same_day: false } => t("Tomorrow morning"),
            };
            let w = weak.clone();
            choices = choices.child(
                choice(("remind-preset", i))
                    .child(div().child(name.into_owned()))
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(13.))
                            .text_color(p.fg_muted)
                            .child(self.shown(at)),
                    )
                    .when(!busy, |d| {
                        d.on_click(move |_, window, cx| {
                            let _ = w.update(cx, |v, cx| v.set(at, window, cx));
                        })
                    }),
            );
        }
        let w = weak.clone();
        choices = choices.child(
            choice(("remind-custom", 0))
                .child(div().child(t("Pick a time").into_owned()))
                .child(
                    Icon::new(if self.custom {
                        L::ChevronUp
                    } else {
                        L::ChevronDown
                    })
                    .size(px(16.))
                    .text_color(parts::icon_neutral(&p)),
                )
                .when(!busy, |d| {
                    d.on_click(move |_, _, cx| {
                        let _ = w.update(cx, |v, cx| {
                            v.custom = !v.custom;
                            cx.notify();
                        });
                    })
                }),
        );
        fields = fields.child(choices);
        if self.custom {
            fields = fields.child(super::events::date_time_card(
                &p,
                DateFieldProps {
                    id: "remind-custom-at",
                    label: t("Remind me at").into_owned(),
                    value: Some(self.at),
                    min: Some(Local::now()),
                    disabled: self.busy,
                    // the field says the zone itself
                    helper: None,
                    error: None,
                    pick: self.pick,
                },
                false,
                weak.clone(),
                |v: &mut Self| &mut v.pick,
                Self::set_at,
            ));
        }
        let editing = self.reminder.is_some();
        let mut frame = Frame::new("remind-message")
            .title(
                if editing {
                    t("Change the time")
                } else {
                    t("Remind me")
                }
                .into_owned(),
            )
            .error(self.error.clone())
            .disabled(self.busy)
            .child(fields)
            .action(Action::cancel());
        if self.custom {
            frame = frame.action(
                Action::new(
                    if editing {
                        t("Save")
                    } else {
                        t("Set reminder")
                    }
                    .into_owned(),
                )
                .loading(self.busy)
                .on_click(act(&me, Self::set_custom)),
            );
        }
        frame
    }
}

// --------------------------------------------------- ForwardMessage.tsx

/// Longest note the server takes
const NOTE_MAX: usize = 1000;

#[derive(Clone)]
struct Target {
    id: String,
    kind: &'static str,
    name: String,
    place: String,
    image: Option<String>,
    /// The person of a private chat: their frame stands around the picture
    person: Option<String>,
    updated: i64,
}

/// `forwardChannels`: the places this person can write in, searched by name
/// and server, most recent first; mature messages only to mature places.
fn forward_targets(state: &AppState, source: &str, query: &str, limit: usize) -> Vec<Target> {
    let store = &state.store;
    let mature_of = |c: &v0::Channel| -> bool {
        match c {
            v0::Channel::TextChannel { nsfw, server, .. } => {
                *nsfw || store.servers.get(server).is_some_and(|s| s.nsfw)
            }
            v0::Channel::Group { nsfw, .. } => *nsfw,
            _ => false,
        }
    };
    let source_mature = store.channels.get(source).is_some_and(mature_of);
    let needle = query.trim().to_lowercase();
    let mut list: Vec<Target> = Vec::new();
    for c in store.channels.values() {
        let (kind, last) = match c {
            v0::Channel::SavedMessages { .. } => ("SavedMessages", None),
            v0::Channel::DirectMessage {
                active,
                last_message_id,
                ..
            } => {
                if !*active {
                    continue;
                }
                ("DirectMessage", last_message_id.clone())
            }
            v0::Channel::Group {
                last_message_id, ..
            } => ("Group", last_message_id.clone()),
            v0::Channel::TextChannel {
                last_message_id,
                voice,
                forum,
                ..
            } => {
                if forum.is_some() || voice.is_some() {
                    continue;
                }
                ("TextChannel", last_message_id.clone())
            }
            _ => continue,
        };
        let id = c.id().to_owned();
        if !zrzur_core::permissions::can(
            store,
            &id,
            zrzur_core::permissions::Permission::SendMessage,
        ) {
            continue;
        }
        if source_mature && !mature_of(c) {
            continue;
        }
        let name = crate::ui::chat::channel_name(state, &id);
        let (place, image) = match c {
            v0::Channel::DirectMessage { .. } => (
                t("Direct message").into_owned(),
                store
                    .dm_partner(c)
                    .and_then(|u| user_avatar(state, &u.id, None)),
            ),
            v0::Channel::Group { icon, .. } => (
                t("Group").into_owned(),
                icon.as_ref()
                    .and_then(|f| crate::ui::avatar::file_url(state, f)),
            ),
            v0::Channel::SavedMessages { user, .. } => {
                (t("Only you").into_owned(), user_avatar(state, user, None))
            }
            v0::Channel::TextChannel { server, .. } => (
                store
                    .servers
                    .get(server)
                    .map(|s| s.name.clone())
                    .unwrap_or_default(),
                None,
            ),
            _ => (String::new(), None),
        };
        if !needle.is_empty() && !format!("{name}\n{place}").to_lowercase().contains(&needle) {
            continue;
        }
        let updated = last
            .as_deref()
            .map(crate::ui::time::ulid_ms)
            .unwrap_or_else(|| crate::ui::time::ulid_ms(&id));
        list.push(Target {
            id,
            kind,
            name,
            place,
            image,
            person: match c {
                v0::Channel::DirectMessage { .. } => store.dm_partner(c).map(|u| u.id.clone()),
                v0::Channel::SavedMessages { user, .. } => Some(user.clone()),
                _ => None,
            },
            updated,
        });
    }
    list.sort_by(|a, b| b.updated.cmp(&a.updated));
    list.truncate(limit);
    list
}

/// "Forward message": a copy goes to one place, with an optional note.
pub fn open_forward_message(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    channel: &str,
    message: &str,
) -> Entity<ForwardMessage> {
    let view =
        cx.new(|cx| ForwardMessage::new(state.clone(), channel.into(), message.into(), window, cx));
    frame::open(window, cx, Size::Md, false, view.clone());
    view.read(cx)
        .query
        .clone()
        .update(cx, |s, cx| s.focus(window, cx));
    super::dev_view(cx, &view, ForwardMessage::dev);
    view
}

/// The same box for a text of ours (an invite to an activity): an ordinary
/// message to the place chosen. `title`, `line`: over the box.
/// `without`: a chat that is not offered.
/// `page`: a page asked for it and hears how it ended; the field then waits
/// for a press of the person.
pub fn open_send_text(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    title: String,
    line: String,
    text: String,
    without: String,
    page: Option<crate::ui::activity::Reply<()>>,
) {
    let asked = page.is_some();
    let view = cx.new(|cx| {
        let mut v = ForwardMessage::new(state.clone(), String::new(), String::new(), window, cx);
        v.text = Some((title, line, text));
        v.without = Some(without);
        v.refresh(cx);
        if let Some(mut reply) = page {
            v._subs
                .extend(crate::ui::activity::close_when_over(window, cx));
            reply.shown();
            v.page = Some((frame::Hold::default(), reply));
        }
        v
    });
    frame::open(window, cx, Size::Md, false, view.clone());
    super::dev_view(cx, &view, ForwardMessage::dev);
    if !asked {
        view.read(cx)
            .query
            .clone()
            .update(cx, |s, cx| s.focus(window, cx));
    }
}

/// What an activity's page wants to share: a picture, or the link to it.
/// The words are the page's; the person sees and may change them.
pub struct SendMore {
    pub title: String,
    pub words: Option<String>,
    /// the activity's name: whose words they are
    pub by: Option<String>,
    pub link: Option<String>,
    /// the link opens the activity wherever one is, not a certain room
    pub anywhere: bool,
    pub picture: Option<(std::sync::Arc<Vec<u8>>, gpui::ImageFormat)>,
}

/// The same box for [`SendMore`]; the page hears only whether it was sent.
#[cfg(windows)]
pub fn open_send_more(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    more: SendMore,
    mut reply: crate::ui::activity::Reply<()>,
) {
    let line = match more.link {
        Some(_) if more.anywhere => {
            t("They get a card of the activity. Whoever may open it can start it where they are.")
        }
        Some(_) => t("They get a card with the room. Only who may enter the room can join."),
        None => t("Only the place you choose gets it. The activity doesn't learn who."),
    };
    // the room's own people see that it runs: its chat is not offered
    let own = more
        .link
        .as_ref()
        .filter(|_| !more.anywhere)
        .and_then(|_| crate::voice::get(cx)?.read(cx).channel.clone());
    let view = cx.new(|cx| {
        let mut v = ForwardMessage::new(state.clone(), String::new(), String::new(), window, cx);
        v.without = own;
        v.refresh(cx);
        let line = match more.link {
            Some(_) => format!(
                "{line}\n{}",
                t("The activity can learn that this link is from you.")
            ),
            None => line.into_owned(),
        };
        v.text = Some((more.title, line, more.link.unwrap_or_default()));
        if let Some(words) = more.words {
            v.suggested = more.by.map(|by| (words.clone(), by));
            v.note.update(cx, |s, cx| s.set_value(words, window, cx));
        }
        v.more = Some(more.picture.map(|(bytes, kind)| {
            let shown = crate::ui::activity::picture_preview(&bytes, kind);
            (bytes, kind, shown)
        }));
        v._subs
            .extend(crate::ui::activity::close_when_over(window, cx));
        reply.shown();
        v.page = Some((frame::Hold::default(), reply));
        v
    });
    frame::open(window, cx, Size::Md, false, view.clone());
    super::dev_view(cx, &view, ForwardMessage::dev);
}

/// A picture to send, and as it is shown
type Shown = (
    std::sync::Arc<Vec<u8>>,
    gpui::ImageFormat,
    (
        std::sync::Arc<gpui::Image>,
        fn(std::sync::Arc<gpui::Image>) -> AnyElement,
    ),
);

/// Where Enter or the button sends. A text of ours goes only where the person
/// said; a forwarded message goes to the first one found on Enter, as in
/// quick search.
fn goes_to<'a>(
    text: bool,
    enter: bool,
    selected: Option<&str>,
    targets: &'a [Target],
) -> Option<&'a Target> {
    targets
        .iter()
        .find(|t| Some(t.id.as_str()) == selected)
        .or_else(|| targets.first().filter(|_| enter && !text))
}

pub struct ForwardMessage {
    /// a page asked for the box
    page: Option<(frame::Hold, crate::ui::activity::Reply<()>)>,
    text: Option<(String, String, String)>,
    /// a chat that is not offered
    without: Option<String>,
    /// for an activity's page: a note goes along, and maybe a picture
    more: Option<Option<Shown>>,
    /// what the page wrote into the note, and its name: said while it stands
    suggested: Option<(String, String)>,
    state: Entity<AppState>,
    channel: String,
    message: String,
    query: Entity<InputState>,
    note: Entity<InputState>,
    selected: Option<String>,
    targets: Vec<Target>,
    sending: bool,
    error: Option<String>,
    /// one key for this window, so a double press sends once
    key: String,
    _subs: Vec<Subscription>,
}

impl ForwardMessage {
    fn new(
        state: Entity<AppState>,
        channel: String,
        message: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let query = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(t("Search conversations and channels").into_owned())
        });
        let note = cx.new(|cx| InputState::new(window, cx));
        let subs = vec![
            cx.subscribe_in(
                &query,
                window,
                |this: &mut Self, _, ev: &InputEvent, window, cx| match ev {
                    InputEvent::Change => {
                        this.refresh(cx);
                        cx.notify();
                    }
                    InputEvent::PressEnter { .. } => this.send_first(window, cx),
                    _ => {}
                },
            ),
            cx.observe(&note, |_, _, cx| cx.notify()),
        ];
        let mut this = Self {
            page: None,
            text: None,
            without: None,
            more: None,
            suggested: None,
            state,
            channel,
            message,
            query,
            note,
            selected: None,
            targets: vec![],
            sending: false,
            error: None,
            key: crate::ui::menus::prefs::ulid(),
            _subs: subs,
        };
        this.refresh(cx);
        this
    }

    fn refresh(&mut self, cx: &App) {
        let q = self.query.read(cx).value().to_string();
        self.targets = forward_targets(self.state.read(cx), &self.channel, &q, 50);
        self.targets
            .retain(|t| Some(&t.id) != self.without.as_ref());
    }

    /// `type <query>`, `pick <n>`, `note <text>`, `ok`
    pub fn dev(&mut self, cmd: &str, arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            "type" => self
                .query
                .update(cx, |s, cx| s.set_value(arg.to_owned(), window, cx)),
            "pick" => {
                self.selected = self
                    .targets
                    .get(arg.parse::<usize>().unwrap_or(0))
                    .map(|t| t.id.clone())
            }
            "note" => self
                .note
                .update(cx, |s, cx| s.set_value(arg.to_owned(), window, cx)),
            "ok" => self.send(window, cx),
            _ => {}
        }
        self.refresh(cx);
        cx.notify();
    }

    fn chosen(&self, enter: bool) -> Option<Target> {
        goes_to(
            self.text.is_some(),
            enter,
            self.selected.as_deref(),
            &self.targets,
        )
        .cloned()
    }

    fn send_first(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.send_to(true, window, cx);
    }

    fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.send_to(false, window, cx);
    }

    fn send_to(&mut self, first_if_none: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(target) = self.chosen(first_if_none) else {
            return;
        };
        if self.sending
            || self
                .page
                .as_ref()
                .is_some_and(|(hold, _)| !hold.ready(window))
        {
            return;
        }
        self.selected = Some(target.id.clone());
        let label = if target.kind == "SavedMessages" {
            t("Saved notes").into_owned()
        } else {
            target.name.clone()
        };
        if let Some((_, _, text)) = &self.text {
            let text = text.clone();
            let note: String = self
                .note
                .read(cx)
                .value()
                .trim()
                .chars()
                .take(NOTE_MAX)
                .collect();
            let picture = self
                .more
                .as_ref()
                .and_then(|m| m.as_ref())
                .map(|(bytes, kind, _)| {
                    let (end, content_type) = if *kind == gpui::ImageFormat::Png {
                        ("png", "image/png")
                    } else {
                        ("jpg", "image/jpeg")
                    };
                    crate::state::OutgoingFile {
                        name: format!("picture.{end}"),
                        size: bytes.len() as u64,
                        content_type: content_type.into(),
                        source: crate::state::FileSource::Bytes(bytes.clone()),
                    }
                });
            self.state.update(cx, |s, cx| match picture {
                Some(file) => s.send_with_files(&target.id, &note, vec![], vec![file], cx),
                None => {
                    // the link stands alone in its message: only then it is
                    // drawn as a card
                    if !note.is_empty() {
                        s.send_message(&target.id, &note, vec![], cx);
                    }
                    s.send_message(&target.id, &text, vec![], cx);
                }
            });
            if let Some((_, reply)) = &mut self.page {
                reply.yes(());
            }
            window.close_dialog(cx);
            let done =
                crate::ui::kit::snackbar::SnackbarItem::new(tf("Sent to {0}", &[arg(label)]));
            crate::ui::kit::snackbar::Snackbars::show(done, cx);
            return;
        }
        self.error = None;
        self.sending = true;
        cx.notify();
        let note: String = self.note.read(cx).value().chars().take(NOTE_MAX).collect();
        let (channel, message, key) =
            (self.channel.clone(), self.message.clone(), self.key.clone());
        let to = target.id.clone();
        let Some(api) = self.state.read(cx).api.clone() else {
            return;
        };
        cx.spawn_in(window, async move |this, cx| {
            let r = crate::runtime::run(async move {
                api.forward_message(&to, &channel, &message, Some(&note), &key)
                    .await
            })
            .await;
            let _ = this.update_in(cx, |this: &mut Self, window, cx| {
                this.sending = false;
                match r {
                    Ok(Ok(_)) => {
                        window.close_dialog(cx);
                        crate::ui::kit::snackbar::Snackbars::show(
                            crate::ui::kit::snackbar::SnackbarItem::new(tf(
                                "Forwarded to {0}",
                                &[arg(label)],
                            )),
                            cx,
                        );
                    }
                    Ok(Err(e)) => {
                        // a refusal from the server: the next try is a new request
                        if !e.is_network() {
                            this.key = crate::ui::menus::prefs::ulid();
                        }
                        this.error = Some(super::error_message(&e));
                    }
                    Err(e) => this.error = Some(e.to_string()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// `Preview`: who wrote it, then two lines of it.
    fn preview(&self, cx: &App) -> AnyElement {
        let p = colors(cx);
        let s = self.state.read(cx);
        let m = find_message(s, &self.channel, &self.message);
        let (author, text) = match &m {
            Some(m) => {
                let content = m.content.as_deref().unwrap_or_default().trim().to_owned();
                let text = if !content.is_empty() {
                    content
                } else if m.attachments.as_ref().is_some_and(|a| !a.is_empty()) {
                    t("Files only").into_owned()
                } else {
                    t("Embed only").into_owned()
                };
                (
                    author_name(s, m, server_of(s, &self.channel).as_deref()),
                    text,
                )
            }
            None => (String::new(), String::new()),
        };
        v_flex()
            .w_full()
            .min_w_0()
            .gap(px(4.))
            .p(px(12.))
            .rounded(px(frame::BOX_RADIUS))
            .bg(frame::box_bg())
            .border_1()
            .border_color(frame::box_border())
            .child(
                div()
                    .text_size(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(p.fg_muted)
                    .child(author),
            )
            .child(
                div()
                    .text_size(px(14.))
                    .text_color(p.fg_primary)
                    .text_ellipsis()
                    .line_clamp(2)
                    .child(text),
            )
            .into_any_element()
    }
}

impl Render for ForwardMessage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::ui::stream_privacy::private(
            crate::ui::stream_privacy::Private::Conversations,
            window,
        );
        let me = cx.entity();
        let p = colors(cx);
        let (hover, accent, ours) = (p.hover, p.accent, self.text.is_some());
        let mut list = v_flex()
            .id("forward-targets")
            .w_full()
            .gap(px(4.))
            .max_h(px(280.))
            .overflow_y_scroll()
            .p(px(12.))
            .rounded(px(10.))
            .border_1()
            .border_color(parts::border_subtle());
        if self.targets.is_empty() {
            list = list.child(
                div()
                    .p(px(12.))
                    .text_size(px(14.))
                    .text_color(p.fg_muted)
                    .child(t("Nothing found. Try another name.").into_owned()),
            );
        }
        for (i, target) in self.targets.iter().enumerate() {
            let is_selected = self.selected.as_deref() == Some(target.id.as_str());
            let label = if target.kind == "SavedMessages" {
                t("Saved notes").into_owned()
            } else {
                target.name.clone()
            };
            let mark: AnyElement = if target.kind == "TextChannel" {
                div()
                    .flex_none()
                    .size(px(32.))
                    .flex()
                    .items_center()
                    .justify_center()
                    // bare `#`, no tile (Maher 2026-12-15)
                    .child(Icon::new(L::Hash).size(px(20.)).text_color(if is_selected {
                        accent
                    } else {
                        parts::icon_muted()
                    }))
                    .into_any_element()
            } else {
                let face = avatar(target.image.clone(), 32., &p, None).into_any_element();
                match &target.person {
                    Some(id) => crate::ui::profile::worn::around(
                        self.state.read(cx),
                        id,
                        32.,
                        "forward",
                        face,
                        cx,
                    ),
                    None => face,
                }
            };
            let id = target.id.clone();
            let w = me.downgrade();
            list = list.child(
                hrow()
                    .id(("forward-target", i))
                    .w_full()
                    .min_h(px(48.))
                    .py(px(8.))
                    .px(px(12.))
                    .gap(px(12.))
                    .items_center()
                    .rounded(px(8.))
                    .cursor_pointer()
                    .text_color(p.fg_primary)
                    // the choice is its border alone, always there so nothing moves
                    .border_2()
                    .border_color(if is_selected {
                        accent
                    } else {
                        gpui::transparent_black()
                    })
                    .when(!is_selected, |d| d.hover(move |d| d.bg(hover)))
                    .child(mark)
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .text_size(px(14.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .truncate()
                                    .child(label),
                            )
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(p.fg_muted)
                                    .truncate()
                                    .child(target.place.clone()),
                            ),
                    )
                    .on_click(move |ev, window, cx| {
                        let double = ev.click_count() >= 2 && !ours;
                        let id = id.clone();
                        let _ = w.update(cx, |v, cx| {
                            v.selected = Some(id);
                            if double {
                                v.send(window, cx);
                            }
                            cx.notify();
                        });
                    }),
            );
        }
        let fields = v_flex()
            .w_full()
            .min_w_0()
            .gap(px(16.))
            .when(self.text.is_none(), |d| d.child(self.preview(cx)))
            .when_some(
                self.more.as_ref().and_then(|m| m.as_ref()),
                |d, (_, _, (picture, draw))| d.child(draw(picture.clone())),
            )
            .child(
                v_flex()
                    .w_full()
                    .gap(px(8.))
                    .child(frame::text_field(
                        window,
                        cx,
                        Some(SharedString::from(t("Send to").into_owned())),
                        &self.query,
                        None,
                    ))
                    .child(list),
            )
            .when(self.text.is_none() || self.more.is_some(), |d| {
                let field = frame::text_field(
                    window,
                    cx,
                    Some(SharedString::from(t("Add a note (optional)").into_owned())),
                    &self.note,
                    Some(NOTE_MAX),
                );
                let by = self
                    .suggested
                    .as_ref()
                    .filter(|(words, _)| self.note.read(cx).value().as_ref() == words)
                    .map(|(_, by)| tf("Suggested by {0}", &[arg(by.clone())]));
                d.child(field.children(by.map(|by| {
                    div()
                        .text_size(px(13.))
                        .line_height(px(18.))
                        .text_color(p.fg_muted)
                        .child(crate::ui::dir_text::says_line(by))
                })))
            })
            .when_some(self.error.clone(), |d, e| {
                d.child(div().text_size(px(14.)).text_color(p.error).child(e))
            });
        Frame::new("forward-message")
            .held(self.page.as_ref().map(|p| &p.0))
            .title(
                self.text
                    .as_ref()
                    .map_or_else(|| t("Forward message").into_owned(), |x| x.0.clone()),
            )
            .description(self.text.as_ref().map_or_else(
                || {
                    t("A copy goes to the place you choose. Nobody it mentions is notified.")
                        .into_owned()
                },
                |x| x.1.clone(),
            ))
            .disabled(self.sending)
            .child(fields)
            .action(Action::cancel().variant(ActionVariant::Text))
            .action(
                Action::new(
                    if self.text.is_some() {
                        t("Send")
                    } else {
                        t("Forward")
                    }
                    .into_owned(),
                )
                .disabled(self.chosen(false).is_none())
                .loading(self.sending)
                .on_click(act(&me, Self::send)),
            )
    }
}

// ------------------------------------------------------------- dev

/// The newest message of a channel, for `last`.
fn last_message(state: &AppState, channel: &str) -> String {
    state
        .store
        .messages
        .get(channel)
        .and_then(|c| c.newest().map(str::to_owned))
        .unwrap_or_default()
}

/// `modal delete-message . <msg|last>`, `pin-message`, `remove-link-previews`,
/// `remind-message`, `forward-message` (same arguments).
pub fn dev_modal(
    name: &str,
    args: &[String],
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
) -> bool {
    let channel = args.first().cloned().unwrap_or_default();
    let message = match args.get(1).map(String::as_str) {
        None | Some("last") => last_message(state.read(cx), &channel),
        Some(m) => m.to_owned(),
    };
    match name {
        "delete-message" => {
            open_delete_message(window, cx, state, &channel, &message);
        }
        "pin-message" => {
            open_pin_message(window, cx, state, &channel, &message);
        }
        "remove-link-previews" => {
            open_remove_link_previews(window, cx, state, &channel, &message);
        }
        "remind-message" => {
            open_remind_message(window, cx, state, &channel, &message, None);
        }
        "forward-message" | "forward" => {
            open_forward_message(window, cx, state, &channel, &message);
        }
        _ => return false,
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_of_ours_goes_only_where_the_person_said() {
        let place = |id: &str| Target {
            person: None,
            id: id.into(),
            kind: "TextChannel",
            name: id.into(),
            place: String::new(),
            image: None,
            updated: 0,
        };
        let all = [place("a"), place("b")];
        let to = |text, enter, chosen| goes_to(text, enter, chosen, &all).map(|t| t.id.clone());
        assert_eq!(to(true, true, None), None, "Enter with nothing chosen");
        assert_eq!(
            to(true, true, Some("gone")),
            None,
            "not in the list any more"
        );
        assert_eq!(to(true, true, Some("b")).as_deref(), Some("b"));
        assert_eq!(to(true, false, Some("b")).as_deref(), Some("b"));
        // forwarding stays as it was
        assert_eq!(to(false, true, None).as_deref(), Some("a"));
        assert_eq!(to(false, false, None), None);
    }
}

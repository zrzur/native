//! Moderation dialogs (lane dlgmsg), ported from `components/modal/modals`:
//!
//! | web                  | here                     |
//! |----------------------|--------------------------|
//! | `KickMember.tsx`     | [`open_kick_member`]     |
//! | `BanMember.tsx`      | [`open_ban_member`]      |
//! | `BanNonMember.tsx`   | [`open_ban_non_member`]  |
//! | `TimeoutMember.tsx`  | [`open_timeout_member`]  |
//! | `RemoveTimeout.tsx`  | [`open_remove_timeout`]  |
//! | `RemoveMember.tsx`   | [`open_remove_member`]   |
//! | `ReportContent.tsx` (+ `safety/labels.tsx`, `safety/styles.ts`) | [`open_report_content`] |

#[allow(unused_imports)]
use crate::ui::kit::select::{SelectItem, SelectMenu}; // (lane controls) the app's one select
use gpui::{
    AnyElement, App, AppContext, Context, Entity, FontWeight, InteractiveElement, IntoElement,
    ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Subscription, Window,
    div, prelude::FluentBuilder, px,
};
use gpui_component::{
    Icon, WindowExt as _,
    input::{InputEvent, InputState, TextareaState},
    v_flex,
};
use gpui_kit_assets::IconName as L;
use serde_json::{Value, json};
use zrzur_core::models as v0;
use zrzur_i18n::t;

use super::frame::{self, Action, ActionVariant, Frame, Size};
use crate::state::AppState;
use crate::ui::avatar::{avatar, user_avatar};
use crate::ui::settings::parts::{self, hrow};
use crate::ui::{arg, colors, is_rtl, tf};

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

/// The web's `showError`: the error dialog of the app.
fn show_error(state: &Entity<AppState>, e: String, cx: &mut App) {
    state.update(cx, |s, cx| s.show_error(e, cx));
}

fn username(state: &Entity<AppState>, user: &str, cx: &App) -> String {
    // (lane people) never empty: a remembered name, "Loading…" or "Unknown user"
    let s = state.read(cx);
    crate::ui::people::username(s, user).unwrap_or_else(|| crate::ui::people::name(s, user, None))
}

/// The person a box is about: the same small card as any other thing a box
/// is about, and what happens to them.
fn about(
    state: &Entity<AppState>,
    user: &str,
    server: Option<&str>,
    what: String,
    cx: &App,
) -> gpui::Div {
    let p = colors(cx);
    let s = state.read(cx);
    let picture = crate::ui::profile::worn::around(
        s,
        user,
        40.,
        "moderation",
        avatar(user_avatar(s, user, server), 40., &p, None).into_any_element(),
        cx,
    );
    frame::subject(&p, picture, username(state, user, cx), Some(what.into()))
}

/// The parts of a box under each other.
fn column_align() -> gpui::Div {
    v_flex().w_full().gap(px(16.))
}

/// `<Text>` in a dialog body: 15/24.
fn body_text(s: impl Into<SharedString>) -> gpui::Div {
    div()
        .w_full()
        .text_size(px(15.))
        .line_height(px(24.))
        .child(crate::ui::dir_text::says(s.into()))
}

/// `useDurationFormat()` (`Intl.DurationFormat`) for the units these
/// dialogs use. `short`: the timeout chips ("5 min", "1 hr"); long: the
/// ban's history choices ("6 hours", "3 days"). CLDR words per language.
fn duration(n: i64, unit: char, short: bool) -> String {
    let lang = zrzur_i18n::locale().code();
    let pattern: &str = match (lang, unit, short) {
        ("de", 'm', true) => "# Min.",
        ("de", 'h', true) => "# Std.",
        ("de", 'd', true) => "# Tg.",
        ("de", 'w', true) => "# W.",
        ("de", 'h', false) => "{0, plural, one {# Stunde} other {# Stunden}}",
        ("de", 'd', false) => "{0, plural, one {# Tag} other {# Tage}}",
        ("fr", 'm', true) => "# min",
        ("fr", 'h', true) => "# h",
        ("fr", 'd', true) => "# j",
        ("fr", 'w', true) => "# sem.",
        ("fr", 'h', false) => "{0, plural, one {# heure} other {# heures}}",
        ("fr", 'd', false) => "{0, plural, one {# jour} other {# jours}}",
        ("es", 'm', true) => "# min",
        ("es", 'h', true) => "# h",
        ("es", 'd', true) => "# d",
        ("es", 'w', true) => "# sem.",
        ("es", 'h', false) => "{0, plural, one {# hora} other {# horas}}",
        ("es", 'd', false) => "{0, plural, one {# día} other {# días}}",
        ("ru", 'm', true) => "# мин",
        ("ru", 'h', true) => "# ч",
        ("ru", 'd', true) => "# дн.",
        ("ru", 'w', true) => "# нед.",
        ("ru", 'h', false) => "{0, plural, one {# час} few {# часа} many {# часов} other {# часа}}",
        ("ru", 'd', false) => "{0, plural, one {# день} few {# дня} many {# дней} other {# дня}}",
        ("ar", 'm', _) => {
            "{0, plural, zero {# دقيقة} one {دقيقة واحدة} two {دقيقتان} few {# دقائق} many {# دقيقة} other {# دقيقة}}"
        }
        ("ar", 'h', _) => {
            "{0, plural, zero {# ساعة} one {ساعة واحدة} two {ساعتان} few {# ساعات} many {# ساعة} other {# ساعة}}"
        }
        ("ar", 'd', _) => {
            "{0, plural, zero {# يوم} one {يوم واحد} two {يومان} few {# أيام} many {# يومًا} other {# يوم}}"
        }
        ("ar", 'w', _) => {
            "{0, plural, zero {# أسبوع} one {أسبوع واحد} two {أسبوعان} few {# أسابيع} many {# أسبوعًا} other {# أسبوع}}"
        }
        ("zh-Hans", 'm', _) => "#分钟",
        ("zh-Hans", 'h', _) => "#小时",
        ("zh-Hans", 'd', _) => "#天",
        ("zh-Hans", 'w', _) => "#周",
        (_, 'm', true) => "# min",
        (_, 'h', true) => "# hr",
        (_, 'd', true) => "{0, plural, one {# day} other {# days}}",
        (_, 'w', true) => "# wk",
        (_, 'h', false) => "{0, plural, one {# hour} other {# hours}}",
        (_, _, _) => "{0, plural, one {# day} other {# days}}",
    };
    let pattern = if pattern.contains('{') {
        pattern.to_owned()
    } else {
        format!("{{0, plural, other {{{pattern}}}}}")
    };
    zrzur_i18n::current().format(&pattern, &[("0", zrzur_i18n::Arg::from(n))])
}

// ------------------------------------------------------- KickMember.tsx

/// "Kick member" with a reason for the audit log.
pub fn open_kick_member(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    server: &str,
    user: &str,
) -> Entity<KickMember> {
    let view = cx.new(|cx| {
        let reason = cx.new(|cx| {
            InputState::new(window, cx).placeholder(t("Shown in the audit log").into_owned())
        });
        let subs = vec![cx.observe(&reason, |_, _, cx| cx.notify())];
        KickMember {
            state: state.clone(),
            server: server.into(),
            user: user.into(),
            reason,
            busy: false,
            _subs: subs,
        }
    });
    frame::open(window, cx, Size::Sm, false, view.clone());
    super::dev_view(cx, &view, KickMember::dev);
    view
}

pub struct KickMember {
    state: Entity<AppState>,
    server: String,
    user: String,
    reason: Entity<InputState>,
    busy: bool,
    _subs: Vec<Subscription>,
}

impl KickMember {
    /// `type <reason>`, `ok`
    pub fn dev(&mut self, cmd: &str, arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            "type" => self
                .reason
                .update(cx, |s, cx| s.set_value(arg.to_owned(), window, cx)),
            "ok" => self.kick(window, cx),
            _ => {}
        }
        cx.notify();
    }

    fn kick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        cx.notify();
        let (server, user) = (self.server.clone(), self.user.clone());
        let reason: String = self.reason.read(cx).value().chars().take(512).collect();
        super::call(
            &self.state,
            window,
            cx,
            move |api| async move { api.kick_with_reason(&server, &user, Some(&reason)).await },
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

impl Render for KickMember {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let me = cx.entity();
        let name = username(&self.state, &self.user, cx);
        Frame::new("kick-member")
            .danger()
            .title(t("Kick member").into_owned())
            .disabled(self.busy)
            .child(
                column_align()
                    .child(about(
                        &self.state,
                        &self.user,
                        Some(&self.server),
                        tf("You are about to kick {0}", &[arg(name)]),
                        cx,
                    ))
                    .child(frame::text_field(
                        window,
                        cx,
                        Some(t("Reason (optional)").into_owned().into()),
                        &self.reason,
                        None,
                    )),
            )
            .action(Action::cancel())
            .action(
                Action::new(t("Kick").into_owned())
                    .icon(L::UserMinus)
                    .variant(ActionVariant::Destructive)
                    .on_click(act(&me, Self::kick)),
            )
    }
}

// --------------------------------------------- BanMember / BanNonMember

/// The "Delete message history" choices, in seconds.
const HISTORY: [i64; 6] = [0, 3600, 21600, 86400, 259200, 604800];

fn history_label(seconds: i64) -> String {
    match seconds {
        0 => t("Don't delete messages").into_owned(),
        s if s < 86400 => duration(s / 3600, 'h', false),
        s => duration(s / 86400, 'd', false),
    }
}

/// "Ban member": a reason and how much of their history to delete.
pub fn open_ban_member(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    server: &str,
    user: &str,
) -> Entity<Ban> {
    open_ban(window, cx, state, server, user, true)
}

/// "Ban user": someone who is not in the server (may already be banned).
pub fn open_ban_non_member(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    server: &str,
    user: &str,
) -> Entity<Ban> {
    open_ban(window, cx, state, server, user, false)
}

fn open_ban(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    server: &str,
    user: &str,
    member: bool,
) -> Entity<Ban> {
    let view = cx.new(|cx| {
        let reason = cx.new(|cx| {
            InputState::new(window, cx).placeholder(t("User broke a certain rule…").into_owned())
        });
        let subs = vec![cx.observe(&reason, |_, _, cx| cx.notify())];
        Ban {
            state: state.clone(),
            server: server.into(),
            user: user.into(),
            member,
            reason,
            delete_seconds: 0,
            busy: false,
            _subs: subs,
        }
    });
    frame::open(window, cx, Size::Md, false, view.clone());
    super::dev_view(cx, &view, Ban::dev);
    view
}

pub struct Ban {
    state: Entity<AppState>,
    server: String,
    user: String,
    /// BanMember (with the history choice) or BanNonMember
    member: bool,
    reason: Entity<InputState>,
    delete_seconds: i64,
    busy: bool,
    _subs: Vec<Subscription>,
}

impl Ban {
    /// `type <reason>`, `history <seconds>`, `ok`
    pub fn dev(&mut self, cmd: &str, arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            "type" => self
                .reason
                .update(cx, |s, cx| s.set_value(arg.to_owned(), window, cx)),
            "history" => self.delete_seconds = arg.parse().unwrap_or(0),
            "ok" => self.ban(window, cx),
            _ => {}
        }
        cx.notify();
    }

    fn ban(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let reason: String = self.reason.read(cx).value().chars().take(1024).collect();
        let body: v0::DataBanCreate = match serde_json::from_value(if self.member {
            json!({ "reason": reason, "delete_message_seconds": self.delete_seconds })
        } else {
            json!({ "reason": reason })
        }) {
            Ok(b) => b,
            Err(_) => return,
        };
        self.busy = true;
        cx.notify();
        let (server, user) = (self.server.clone(), self.user.clone());
        super::call(
            &self.state,
            window,
            cx,
            move |api| async move { api.ban(&server, &user, &body).await },
            |this: &mut Self, r, window, cx| {
                this.busy = false;
                match r {
                    Ok(_) => window.close_dialog(cx),
                    Err(e) => show_error(&this.state, e, cx),
                }
                cx.notify();
            },
        );
    }
}

impl Render for Ban {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let me = cx.entity();
        let p = colors(cx);
        let name = username(&self.state, &self.user, cx);
        let server = self.member.then_some(self.server.as_str());
        let mut col = column_align().child(about(
            &self.state,
            &self.user,
            server,
            tf("You are about to ban {0}", &[arg(name)]),
            cx,
        ));
        if !self.member {
            col = col.child(body_text(
                t("This user is not part of the server and may already be banned").into_owned(),
            ));
        }
        col = col.child(frame::text_field(
            window,
            cx,
            Some(t("Reason").into_owned().into()),
            &self.reason,
            Some(1024),
        ));
        if self.member {
            let weak = me.downgrade();
            let current = self.delete_seconds;
            col = col.child(frame::select_field(
                &p,
                "ban-history",
                Some(t("Delete message history").into_owned().into()),
                history_label(current),
                398.,
                move |mut menu, _, _| {
                    for s in HISTORY {
                        let w = weak.clone();
                        menu = menu.item(
                            SelectItem::new(history_label(s))
                                .checked(s == current)
                                .on_click(move |_, _, cx| {
                                    let _ = w.update(cx, |v, cx| {
                                        v.delete_seconds = s;
                                        cx.notify();
                                    });
                                }),
                        );
                    }
                    menu
                },
            ));
        }
        Frame::new("ban-member")
            .danger()
            .title(
                if self.member {
                    t("Ban member")
                } else {
                    t("Ban user")
                }
                .into_owned(),
            )
            .disabled(self.busy)
            .child(col)
            .action(Action::cancel())
            .action(
                Action::new(t("Ban").into_owned())
                    .icon(L::Ban)
                    .variant(ActionVariant::Destructive)
                    .on_click(act(&me, Self::ban)),
            )
    }
}

// ---------------------------------------------------- TimeoutMember.tsx

/// `DURATION_SECONDS` and their short names.
const TIMEOUTS: [(i64, i64, char); 6] = [
    (60, 1, 'm'),
    (300, 5, 'm'),
    (600, 10, 'm'),
    (3600, 1, 'h'),
    (86400, 1, 'd'),
    (604800, 1, 'w'),
];

/// "Timeout member": six lengths in a connected button group.
pub fn open_timeout_member(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    server: &str,
    user: &str,
) -> Entity<TimeoutMember> {
    let view = cx.new(|_| TimeoutMember {
        state: state.clone(),
        server: server.into(),
        user: user.into(),
        seconds: 60,
        busy: false,
    });
    frame::open(window, cx, Size::Md, false, view.clone());
    super::dev_view(cx, &view, TimeoutMember::dev);
    view
}

pub struct TimeoutMember {
    state: Entity<AppState>,
    server: String,
    user: String,
    seconds: i64,
    busy: bool,
}

impl TimeoutMember {
    /// `pick <seconds>`, `ok`
    pub fn dev(&mut self, cmd: &str, arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            "pick" => self.seconds = arg.parse().unwrap_or(60),
            "ok" => self.timeout(window, cx),
            _ => {}
        }
        cx.notify();
    }

    fn timeout(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        cx.notify();
        let until = chrono::Utc::now() + chrono::Duration::seconds(self.seconds);
        let body = json!({ "timeout": until.to_rfc3339_opts(chrono::SecondsFormat::Millis, true) });
        let (server, user) = (self.server.clone(), self.user.clone());
        super::call(
            &self.state,
            window,
            cx,
            move |api| async move { api.edit_member_value(&server, &user, &body).await },
            |this: &mut Self, r, window, cx| {
                this.busy = false;
                match r {
                    Ok(_) => window.close_dialog(cx),
                    Err(e) => show_error(&this.state, e, cx),
                }
                cx.notify();
            },
        );
    }
}

impl Render for TimeoutMember {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let me = cx.entity();
        let p = colors(cx);
        let name = username(&self.state, &self.user, cx);
        // three to a line, all as wide: a long name in another language
        // made the last one a line of its own
        // (two rows: a grid does not turn round in Arabic)
        let mut buttons = Vec::new();
        for (i, (secs, count, unit)) in TIMEOUTS.into_iter().enumerate() {
            let active = self.seconds == secs;
            let w = me.downgrade();
            let variant = if active {
                parts::Variant::Filled
            } else {
                parts::Variant::Tonal
            };
            let mut b = parts::button(&p, ("timeout", i), "", variant)
                .flex_1()
                .min_w_0()
                .h(px(36.))
                .px(px(10.))
                .child(
                    div()
                        .text_size(px(13.5))
                        .whitespace_nowrap()
                        .child(duration(count, unit, true)),
                )
                .on_click(move |_, _, cx| {
                    let _ = w.update(cx, |v, cx| {
                        v.seconds = secs;
                        cx.notify();
                    });
                });
            // one shape for all, the chosen one by its colour: the group
            // wraps in long languages, so no joined edges
            b = b.rounded(px(10.));
            buttons.push(b);
        }
        let mut group = v_flex().w_full().gap(px(8.));
        let mut buttons = buttons.into_iter().peekable();
        while buttons.peek().is_some() {
            group = group.child(
                hrow()
                    .w_full()
                    .gap(px(8.))
                    .children(buttons.by_ref().take(3)),
            );
        }
        Frame::new("timeout-member")
            .title(t("Timeout member").into_owned())
            .disabled(self.busy)
            .child(
                v_flex()
                    .w_full()
                    .gap(px(15.))
                    .child(about(
                        &self.state,
                        &self.user,
                        Some(&self.server),
                        tf("{0} will not be able to interact with the server until the timeout expires.", &[arg(name)]),
                        cx,
                    ))
                    .child(v_flex().w_full().gap(px(8.)).child(frame::field_label(&p, t("Duration").into_owned())).child(group)),
            )
            .action(Action::cancel())
            .action(Action::new(t("Timeout").into_owned()).on_click(act(&me, Self::timeout)))
    }
}

// ---------------------------------------------------- RemoveTimeout.tsx

pub fn open_remove_timeout(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    server: &str,
    user: &str,
) -> Entity<RemoveTimeout> {
    let view = cx.new(|_| RemoveTimeout {
        state: state.clone(),
        server: server.into(),
        user: user.into(),
        busy: false,
    });
    frame::open(window, cx, Size::Md, false, view.clone());
    super::dev_view(cx, &view, RemoveTimeout::dev);
    view
}

pub struct RemoveTimeout {
    state: Entity<AppState>,
    server: String,
    user: String,
    busy: bool,
}

impl RemoveTimeout {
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
        let (server, user) = (self.server.clone(), self.user.clone());
        let body = json!({ "remove": ["Timeout"] });
        super::call(
            &self.state,
            window,
            cx,
            move |api| async move { api.edit_member_value(&server, &user, &body).await },
            |this: &mut Self, r, window, cx| {
                this.busy = false;
                match r {
                    Ok(_) => window.close_dialog(cx),
                    Err(e) => show_error(&this.state, e, cx),
                }
                cx.notify();
            },
        );
    }
}

impl Render for RemoveTimeout {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let me = cx.entity();
        let name = username(&self.state, &self.user, cx);
        Frame::new("remove-timeout")
            .title(t("Remove timeout").into_owned())
            .disabled(self.busy)
            .child(about(
                &self.state,
                &self.user,
                Some(&self.server),
                tf("{0}'s timeout will be removed and they will be able to interact with the server again.", &[arg(name)]),
                cx,
            ))
            .action(Action::cancel())
            .action(Action::new(t("Remove timeout").into_owned()).variant(ActionVariant::Destructive).on_click(act(&me, Self::remove)))
    }
}

// ----------------------------------------------------- RemoveMember.tsx

/// "Remove member" from a group conversation.
pub fn open_remove_member(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    group: &str,
    user: &str,
) -> Entity<RemoveMember> {
    let view = cx.new(|_| RemoveMember {
        state: state.clone(),
        group: group.into(),
        user: user.into(),
        busy: false,
    });
    frame::open(window, cx, Size::Md, false, view.clone());
    super::dev_view(cx, &view, RemoveMember::dev);
    view
}

pub struct RemoveMember {
    state: Entity<AppState>,
    group: String,
    user: String,
    busy: bool,
}

impl RemoveMember {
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
        let (group, user) = (self.group.clone(), self.user.clone());
        super::call(
            &self.state,
            window,
            cx,
            move |api| async move { api.remove_group_member(&group, &user).await },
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

impl Render for RemoveMember {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let me = cx.entity();
        let (name, group) = {
            let s = self.state.read(cx);
            let name = s
                .store
                .user(&self.user)
                .map(|u| u.display_name.clone().unwrap_or_else(|| u.username.clone()))
                .unwrap_or_default();
            let group = match s.store.channels.get(&self.group) {
                Some(v0::Channel::Group { name, .. }) => name.clone(),
                _ => String::new(),
            };
            (name, group)
        };
        Frame::new("remove-member")
            .danger()
            .title(t("Remove member").into_owned())
            .disabled(self.busy)
            .child(column_align().child(about(
                &self.state,
                &self.user,
                None,
                tf(
                    "Are you sure you want to remove {0} from {1}?",
                    &[arg(name), arg(group)],
                ),
                cx,
            )))
            .action(Action::cancel())
            .action(
                Action::new(t("Remove").into_owned())
                    .icon(L::UserMinus)
                    .variant(ActionVariant::Destructive)
                    .on_click(act(&me, Self::remove)),
            )
    }
}

// ----------------------------------------------------- ReportContent.tsx

const DESCRIPTION_MAX: usize = 1000;

/// What the report is about (`ReportTargetSpec`).
#[derive(Clone, Debug, Default)]
pub struct ReportTarget {
    /// `SafetyTargetKind`: User, Bot, Message, Server, Channel, Attachment,
    /// Webhook, CommunityItem, Invite, Application, DiscoverServer,
    /// DiscoverBot, Team
    pub kind: String,
    pub id: String,
    pub message_id: Option<String>,
    pub server_id: Option<String>,
    pub label: Option<String>,
    pub image: Option<String>,
    pub effect: bool,
}

fn find_message<'a>(state: &'a AppState, id: &str) -> Option<&'a v0::Message> {
    state.store.messages.values().find_map(|c| c.by_id.get(id))
}

impl ReportTarget {
    /// `toSpec`: fills the label and picture from the store (a user, a bot,
    /// a server or a message), as the web does from its objects.
    pub fn from_store(
        state: &AppState,
        kind: &str,
        id: &str,
        message: Option<String>,
        label: Option<String>,
    ) -> Self {
        let mut spec = ReportTarget {
            kind: kind.to_owned(),
            id: id.to_owned(),
            label,
            ..Default::default()
        };
        match kind {
            "User" | "Bot" => {
                if let Some(u) = state.store.user(id) {
                    spec.kind = if u.bot.is_some() {
                        "Bot".into()
                    } else {
                        "User".into()
                    };
                    spec.label = spec.label.or_else(|| {
                        Some(u.display_name.clone().unwrap_or_else(|| u.username.clone()))
                    });
                }
                spec.image = user_avatar(state, id, None);
                if let Some(m) = message {
                    spec.server_id = find_message(state, &m).and_then(|msg| {
                        match state.store.channels.get(&msg.channel) {
                            Some(v0::Channel::TextChannel { server, .. }) => Some(server.clone()),
                            _ => None,
                        }
                    });
                    spec.message_id = Some(m);
                }
            }
            "Server" => {
                if let Some(s) = state.store.servers.get(id) {
                    spec.label = spec.label.or_else(|| Some(s.name.clone()));
                    spec.image = s
                        .icon
                        .as_ref()
                        .and_then(|f| crate::ui::avatar::file_url(state, f));
                }
            }
            "Message" => {
                if let Some(msg) = find_message(state, id) {
                    let author = crate::ui::people::name_in(&state.store, &msg.author, None);
                    spec.label = spec.label.or_else(|| {
                        msg.content
                            .clone()
                            .filter(|c| !c.is_empty())
                            .or(Some(author))
                    });
                    spec.image = user_avatar(state, &msg.author, None);
                }
            }
            _ => {}
        }
        spec
    }
}

/// Report to Zrzur Trust & Safety: reason, optional sub-reason, details, a
/// summary, then a reference to keep.
pub fn open_report_content(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    target: ReportTarget,
) -> Entity<ReportContent> {
    let view = cx.new(|cx| ReportContent::new(state.clone(), target, window, cx));
    frame::open(window, cx, Size::Md, false, view.clone());
    super::dev_view(cx, &view, ReportContent::dev);
    view.update(cx, |v, cx| v.load_reasons(window, cx));
    view
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Step {
    Reason,
    Sub,
    Details,
    Review,
    Done,
}

pub struct ReportContent {
    state: Entity<AppState>,
    spec: ReportTarget,
    step: Step,
    reasons: Option<Result<Vec<Value>, String>>,
    category: Option<String>,
    sub: Option<String>,
    description: Entity<TextareaState>,
    busy: bool,
    error: Option<String>,
    receipt: Option<Value>,
    _subs: Vec<Subscription>,
}

/// `labels.category`: name and one-line hint.
fn category_label(c: &str) -> (String, String) {
    let (n, h) = match c {
        "Harassment" => (
            "Harassment or bullying",
            "Insults, targeting someone, unwanted contact or raids",
        ),
        "HateOrThreats" => (
            "Hate or threats",
            "Attacks on a group, or threats of violence",
        ),
        "Spam" => ("Spam", "Unwanted ads, mass mentions or fake engagement"),
        "ScamFraud" => ("Scam or fraud", "Phishing, fake giveaways or money scams"),
        "Impersonation" => (
            "Impersonation",
            "Pretending to be you, someone else or Zrzur",
        ),
        "MaliciousLinks" => (
            "Malicious links",
            "Links that lead to phishing or harmful sites",
        ),
        "Malware" => ("Malware", "Files or links that try to harm devices"),
        "PrivacyViolation" => ("Privacy violation", "Collecting or misusing people's data"),
        "PersonalInformation" => (
            "Sharing personal information",
            "Someone's address, documents or private images without consent",
        ),
        "SexualContent" => (
            "Sexual or exploitative content",
            "Unwanted sexual content, or anything involving a minor",
        ),
        "SelfHarm" => ("Self-harm or suicide", "Someone may be at risk"),
        "IllegalContent" => (
            "Illegal content",
            "Illegal goods, extortion, hacking or extreme violence",
        ),
        "BotAbuse" => (
            "Bot abuse",
            "A bot sends spam, abuses commands or asks for too much",
        ),
        "MisleadingApplication" => (
            "Misleading application",
            "An app that misrepresents what it does or where its links go",
        ),
        "UnauthorisedContent" => (
            "Unauthorised content",
            "Content shared without the owner's permission",
        ),
        "IntellectualProperty" => (
            "Copyright or trademark",
            "Your work or brand used without permission",
        ),
        "Underage" => (
            "Under minimum age",
            "The user appears to be too young for Zrzur",
        ),
        "Other" => ("Something else", "Tell us what's wrong in your own words"),
        other => return (other.to_owned(), String::new()),
    };
    (t(n).into_owned(), t(h).into_owned())
}

/// `labels.subcategory`
fn subcategory_label(s: &str) -> String {
    let m = match s {
        "flashing" => "Flashing or harmful: it could cause seizures",
        "targeted" => "Targeted at me or someone else",
        "bullying" => "Bullying",
        "unwanted_contact" => "Unwanted contact",
        "raid" => "Raid",
        "hate_speech" => "Hate speech",
        "violent_threat" => "Threat of violence",
        "violent_extremism" => "Violent extremism",
        "unsolicited_ads" => "Unsolicited ads",
        "mass_mentions" => "Mass mentions",
        "fake_engagement" => "Fake engagement",
        "phishing" => "Phishing",
        "fake_giveaway" => "Fake giveaway",
        "financial_scam" => "Money scam",
        "account_trading" => "Selling or trading accounts",
        "impersonates_me" => "Pretends to be me",
        "impersonates_someone" => "Pretends to be someone else",
        "impersonates_zrzur" | "impersonates_zarzour" => "Pretends to be Zrzur staff",
        "doxxing" => "Address or documents",
        "address_or_phone" => "Home address or phone number",
        "private_images" => "Private images",
        "unsolicited" => "Unwanted sexual content",
        "non_consensual" => "Shared without consent",
        "minor_safety" => "Involves a minor",
        "self_harm" => "Self-harm",
        "suicide" => "Suicide",
        "drugs_goods" => "Drugs or illegal goods",
        "extortion" => "Extortion or blackmail",
        "hacking" => "Hacking",
        "violent_gore" => "Extreme violence or gore",
        "spam_dms" => "Sends spam DMs",
        "command_abuse" => "Abuses commands",
        "excessive_permissions" => "Asks for too many permissions",
        "asks_password" => "Asks for your password",
        "fake_features" => "Fake features",
        "deceptive_oauth" => "Misleading sign-in or permissions",
        "fraudulent_links" => "Fraudulent links",
        "copyright" => "Copyright",
        "trademark" => "Trademark",
        other => return other.to_owned(),
    };
    t(m).into_owned()
}

/// `labels.kind`
fn kind_label(k: &str) -> String {
    let m = match k {
        "User" => "User",
        "Message" => "Message",
        "Server" => "Server",
        "Channel" => "Channel",
        "Bot" => "Bot",
        "Application" => "Application",
        "CommunityItem" => "Community design",
        "Attachment" => "Attachment",
        "Invite" => "Invite",
        "Webhook" => "Webhook",
        "DiscoverServer" => "Discover server listing",
        "DiscoverBot" => "Discover bot listing",
        "Team" => "Team",
        other => return other.to_owned(),
    };
    t(m).into_owned()
}

/// `labels.receipt`
fn receipt_label(s: &str) -> String {
    let m = match s {
        "Submitted" => "Received",
        "InReview" => "In review",
        "NeedsInfo" => "We need more information",
        "ActionTaken" => "Action taken",
        "NoViolation" => "No violation found",
        "Closed" => "Closed",
        other => return other.to_owned(),
    };
    t(m).into_owned()
}

impl ReportContent {
    fn new(
        state: Entity<AppState>,
        spec: ReportTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let description = cx.new(|cx| {
            TextareaState::new(window, cx).spell_checker(crate::ui::spellcheck::checker())
                .auto_grow(3, 8)
                .placeholder(t("Describe what happened. Don't paste private information you don't need to share.").into_owned())
        });
        let subs = vec![cx.subscribe_in(
            &description,
            window,
            |_: &mut Self, _, _: &InputEvent, _, cx| cx.notify(),
        )];
        Self {
            state,
            spec,
            step: Step::Reason,
            reasons: None,
            category: None,
            sub: None,
            description,
            busy: false,
            error: None,
            receipt: None,
            _subs: subs,
        }
    }

    fn description(&self, cx: &App) -> String {
        self.description.read(cx).value().to_string()
    }

    /// `reason <n>`, `sub <n>`, `skip`, `type <text>`, `next`, `back`, `send`
    pub fn dev(&mut self, cmd: &str, arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            "reason" => {
                let i = arg.parse::<usize>().unwrap_or(0);
                let entry = self
                    .reasons
                    .as_ref()
                    .and_then(|r| r.as_ref().ok())
                    .and_then(|l| l.get(i).cloned());
                if let Some(e) = entry {
                    self.pick(&e, cx);
                }
            }
            "sub" => {
                if let Some(s) = self
                    .subcategories()
                    .get(arg.parse::<usize>().unwrap_or(0))
                    .cloned()
                {
                    self.sub = Some(s);
                    self.step = Step::Details;
                }
            }
            "skip" => self.skip(window, cx),
            "type" => self
                .description
                .update(cx, |s, cx| s.set_value(arg.to_owned(), window, cx)),
            "next" => self.next(window, cx),
            "back" => self.back(window, cx),
            "send" => self.send(window, cx),
            _ => {}
        }
        cx.notify();
    }

    fn load_reasons(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.reasons = None;
        cx.notify();
        let kind = self.spec.kind.clone();
        super::call(
            &self.state,
            window,
            cx,
            move |api| async move { api.safety_reasons(&kind).await },
            |this: &mut Self, r, _, cx| {
                this.reasons = Some(r.map(|v| v.as_array().cloned().unwrap_or_default()));
                cx.notify();
            },
        );
    }

    fn option(&self) -> Option<Value> {
        let c = self.category.as_deref()?;
        self.reasons
            .as_ref()?
            .as_ref()
            .ok()?
            .iter()
            .find(|e| e.get("category").and_then(Value::as_str) == Some(c))
            .cloned()
    }

    fn needs_description(&self) -> bool {
        self.option()
            .and_then(|o| o.get("needs_description").and_then(Value::as_bool))
            .unwrap_or(false)
    }

    /// flashing is about effects and other moving designs only
    fn subcategories_of(&self, entry: &Value) -> Vec<String> {
        entry
            .get("subcategories")
            .and_then(Value::as_array)
            .map(|l| {
                l.iter()
                    .filter_map(Value::as_str)
                    .filter(|s| *s != "flashing" || self.spec.kind == "CommunityItem")
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default()
    }

    fn subcategories(&self) -> Vec<String> {
        self.option()
            .map(|o| self.subcategories_of(&o))
            .unwrap_or_default()
    }

    /// the urgent reason needs no words: the sooner it is sent the better
    fn description_ok(&self, cx: &App) -> bool {
        self.sub.as_deref() == Some("flashing")
            || !self.needs_description()
            || self.description(cx).trim().chars().count() >= 10
    }

    fn pick(&mut self, entry: &Value, cx: &mut Context<Self>) {
        let category = entry
            .get("category")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let all: Vec<String> = entry
            .get("subcategories")
            .and_then(Value::as_array)
            .map(|l| {
                l.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        if self.sub.as_ref().is_some_and(|s| !all.contains(s)) {
            self.sub = None;
        }
        self.category = Some(category);
        self.error = None;
        self.step = if self.subcategories_of(entry).is_empty() {
            Step::Details
        } else {
            Step::Sub
        };
        cx.notify();
    }

    fn back(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.error = None;
        self.step = match self.step {
            Step::Review => Step::Details,
            Step::Details if !self.subcategories().is_empty() => Step::Sub,
            _ => Step::Reason,
        };
        cx.notify();
    }

    fn skip(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.sub = None;
        self.step = Step::Details;
        cx.notify();
    }

    fn next(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if self.description_ok(cx) {
            self.step = Step::Review;
            cx.notify();
        }
    }

    fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // one report per dialog, however often the button is pressed
        if self.busy || self.receipt.is_some() {
            return;
        }
        let Some(category) = self.category.clone() else {
            return;
        };
        let Some(api) = self.state.read(cx).api.clone() else {
            return;
        };
        self.busy = true;
        self.error = None;
        cx.notify();
        let description: String = self
            .description(cx)
            .trim()
            .chars()
            .take(DESCRIPTION_MAX)
            .collect();
        let s = &self.spec;
        let mut target = json!({ "kind": s.kind, "id": s.id });
        if let Some(m) = &s.message_id {
            target["message_id"] = json!(m);
        }
        if let Some(sv) = &s.server_id {
            target["server_id"] = json!(sv);
        }
        let mut body = json!({ "target": target, "category": category });
        if let Some(sub) = &self.sub {
            body["subcategory"] = json!(sub);
        }
        if !description.is_empty() {
            body["description"] = json!(description);
        }
        cx.spawn_in(window, async move |this, cx| {
            let r = crate::runtime::run(async move { api.safety_report(&body).await }).await;
            let _ = this.update_in(cx, |this: &mut Self, _, cx| {
                this.busy = false;
                match r {
                    Ok(Ok(receipt)) => {
                        this.receipt = Some(receipt);
                        this.step = Step::Done;
                    }
                    Ok(Err(e)) => {
                        this.error = Some(match e.kind().as_deref() {
                            Some("NotFound") => {
                                t("This can't be reported. It may have been deleted, or you can't see it any more.").into_owned()
                            }
                            Some("CannotReportYourself") => t("You can't report yourself or your own content.").into_owned(),
                            Some("TooManyReports") => t(
                                "You've sent a lot of reports today. Try again tomorrow, or choose an urgent reason if someone is in danger.",
                            )
                            .into_owned(),
                            _ => super::error_message(&e),
                        })
                    }
                    Err(e) => this.error = Some(e.to_string()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn title(&self) -> String {
        let m = match self.spec.kind.as_str() {
            "User" => "Report user",
            "Message" => "Report message",
            "Server" => "Report server",
            "Channel" => "Report channel",
            "Bot" => "Report bot",
            "Application" => "Report application",
            "CommunityItem" if self.spec.effect => "Report this effect",
            "CommunityItem" => "Report design",
            "Attachment" => "Report attachment",
            "Invite" => "Report invite",
            "Webhook" => "Report webhook",
            "Team" => "Report team",
            _ => "Report Discover listing",
        };
        t(m).into_owned()
    }

    /// `TargetCard`
    fn target_card(&self, cx: &App) -> AnyElement {
        let p = colors(cx);
        let s = &self.spec;
        hrow()
            .w_full()
            .min_w_0()
            .items_center()
            .gap(px(10.))
            .px(px(12.))
            .py(px(10.))
            .rounded(px(frame::BOX_RADIUS))
            .bg(frame::box_bg())
            .border_1()
            .border_color(frame::box_border())
            .text_color(p.fg_primary)
            .when_some(s.image.clone(), |d, url| {
                d.child(avatar(Some(url), 36., &p, None))
            })
            .child(
                v_flex()
                    .min_w_0()
                    .gap(px(2.))
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(p.fg_secondary)
                            .child(kind_label(&s.kind)),
                    )
                    .child(
                        div()
                            .text_size(px(14.))
                            .text_ellipsis()
                            .line_clamp(3)
                            .child(s.label.clone().unwrap_or_else(|| s.id.clone())),
                    ),
            )
            .into_any_element()
    }

    /// `Notice` (and `data-tone="danger"`)
    fn notice(&self, cx: &App, danger: bool, body: impl IntoElement) -> gpui::Div {
        let p = colors(cx);
        div()
            .w_full()
            .px(px(12.))
            .py(px(10.))
            .rounded(px(frame::BOX_RADIUS))
            .text_size(px(13.))
            .line_height(px(19.))
            .when(!danger, |d| {
                d.bg(frame::box_bg())
                    .border_1()
                    .border_color(frame::box_border())
                    .text_color(p.fg_secondary)
            })
            .when(danger, |d| d.bg(p.error.opacity(0.12)).text_color(p.error))
            .child(body)
    }

    /// `Choice`: a row with a title, a hint and the reading-direction arrow.
    fn choice(
        &self,
        cx: &App,
        id: (&'static str, usize),
        name: String,
        hint: Option<String>,
        pressed: bool,
    ) -> gpui::Stateful<gpui::Div> {
        let p = colors(cx);
        let hover_border = crate::ui::frame::tok::current().border_strong;
        hrow()
            .id(id)
            .w_full()
            .items_center()
            .gap(px(10.))
            .px(px(12.))
            .py(px(10.))
            .rounded(px(crate::ui::kit::shape::field()))
            .border_1()
            .cursor_pointer()
            .text_color(p.fg_primary)
            .when(!pressed, |d| {
                d.border_color(parts::border_subtle())
                    .bg(p.bg_input)
                    .hover(move |d| d.border_color(hover_border))
            })
            .when(pressed, |d| {
                d.border_color(p.accent).bg(p.accent.opacity(0.12))
            })
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.))
                    .child(
                        div()
                            .text_size(px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(name),
                    )
                    .when_some(hint, |d, h| {
                        d.child(div().text_size(px(13.)).text_color(p.fg_muted).child(h))
                    }),
            )
            .child(
                Icon::new(if is_rtl() {
                    L::ChevronLeft
                } else {
                    L::ChevronRight
                })
                .size(px(18.))
                .text_color(p.fg_muted),
            )
    }

    /// `Summary`: a two-column list.
    fn summary(&self, cx: &App, rows: Vec<(String, String)>) -> AnyElement {
        let p = colors(cx);
        let mut grid = v_flex().w_full().gap(px(6.)).text_size(px(14.));
        for (k, v) in rows {
            grid = grid.child(
                hrow()
                    .w_full()
                    .gap(px(14.))
                    .items_start()
                    .child(div().flex_none().text_color(p.fg_muted).child(k))
                    .child(div().flex_1().min_w_0().text_color(p.fg_primary).child(v)),
            );
        }
        grid.into_any_element()
    }
}

impl Render for ReportContent {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let me = cx.entity();
        let p = colors(cx);
        let mut stack = v_flex().w_full().min_w_0().gap(px(12.));
        match self.step {
            Step::Reason => {
                stack = stack.child(self.target_card(cx)).child(div().child(crate::ui::dir_text::says(t(
                    "What's the problem? Your report goes to Zrzur's Trust & Safety team, not to the server's moderators, and the reported person won't know it was you.",
                ))));
                match &self.reasons {
                    None => stack = stack.child(self.notice(cx, false, t("Loading…").into_owned())),
                    Some(Err(_)) => {
                        let w = me.downgrade();
                        let retry = div()
                            .id("retry")
                            .cursor_pointer()
                            .underline()
                            .child(t("Try again").into_owned())
                            .on_click(move |_, window, cx| {
                                let _ = w.update(cx, |v, cx| v.load_reasons(window, cx));
                            });
                        stack = stack.child(
                            self.notice(
                                cx,
                                true,
                                hrow()
                                    .flex_wrap()
                                    .gap(px(4.))
                                    .child(t("The reasons couldn't be loaded.").into_owned())
                                    .child(retry),
                            ),
                        );
                    }
                    Some(Ok(list)) => {
                        let mut choices = v_flex()
                            .id("reasons")
                            .w_full()
                            .gap(px(6.))
                            .max_h(px(420.))
                            .overflow_y_scroll();
                        for (i, entry) in list.clone().into_iter().enumerate() {
                            let c = entry
                                .get("category")
                                .and_then(Value::as_str)
                                .unwrap_or_default()
                                .to_owned();
                            let (name, hint) = category_label(&c);
                            let pressed = self.category.as_deref() == Some(c.as_str());
                            let w = me.downgrade();
                            choices = choices.child(
                                self.choice(cx, ("reason", i), name, Some(hint), pressed)
                                    .on_click(move |_, _, cx| {
                                        let _ = w.update(cx, |v, cx| v.pick(&entry, cx));
                                    }),
                            );
                        }
                        stack = stack.child(choices);
                    }
                }
            }
            Step::Sub => {
                let (name, _) = category_label(self.category.as_deref().unwrap_or_default());
                stack = stack.child(
                    hrow()
                        .flex_wrap()
                        .child(
                            div()
                                .font_weight(FontWeight::BOLD)
                                .text_color(p.fg_primary)
                                .child(name),
                        )
                        .child(format!("\u{a0}· {}", t("Which describes it best?"))),
                );
                let mut choices = v_flex()
                    .id("subs")
                    .w_full()
                    .gap(px(6.))
                    .max_h(px(420.))
                    .overflow_y_scroll();
                for (i, s) in self.subcategories().into_iter().enumerate() {
                    let w = me.downgrade();
                    let pressed = self.sub.as_deref() == Some(s.as_str());
                    choices = choices.child(
                        self.choice(cx, ("sub", i), subcategory_label(&s), None, pressed)
                            .on_click(move |_, _, cx| {
                                let _ = w.update(cx, |v, cx| {
                                    v.sub = Some(s.clone());
                                    v.step = Step::Details;
                                    cx.notify();
                                });
                            }),
                    );
                }
                stack = stack.child(choices);
            }
            Step::Details => {
                if self.category.as_deref() == Some("SelfHarm") {
                    stack = stack.child(self.notice(
                        cx,
                        true,
                        t("If someone is in immediate danger, contact your local emergency services now.").into_owned(),
                    ));
                }
                let label = if self.needs_description() {
                    t("What happened? (required)")
                } else {
                    t("Anything else we should know? (optional)")
                };
                let len = self.description(cx).chars().count();
                stack = stack
                    .child(
                        v_flex()
                            .w_full()
                            .gap(px(8.))
                            .child(frame::field_label(&p, label.into_owned()))
                            .child(
                                crate::ui::kit::text_field::textarea_field(("ta", (&self.description).entity_id()), &self.description, crate::ui::kit::text_field::FieldLook::default().invalid(len > DESCRIPTION_MAX).height(84.).text_size(14.), window, cx),
                            )
                            .child(div().text_size(px(12.)).text_color(p.fg_muted).child(format!("{len} / {DESCRIPTION_MAX}"))),
                    )
                    .child(self.notice(
                        cx,
                        false,
                        crate::ui::dir_text::says(t(
                            "We automatically include the reported content and, for messages, a few messages around it. You don't need to describe anything graphic.",
                        )),
                    ));
            }
            Step::Review => {
                let (name, _) = category_label(self.category.as_deref().unwrap_or_default());
                let reason = match &self.sub {
                    Some(s) => format!("{name} · {}", subcategory_label(s)),
                    None => name,
                };
                let mut rows = vec![(t("Reason").into_owned(), reason)];
                let d = self.description(cx).trim().to_owned();
                if !d.is_empty() {
                    rows.push((t("Details").into_owned(), d));
                }
                stack = stack.child(self.target_card(cx)).child(self.summary(cx, rows)).child(self.notice(
                    cx,
                    false,
                    t("Reporting doesn't remove anything by itself. A reviewer checks the report against the Zrzur guidelines.").into_owned(),
                ));
            }
            Step::Done => {
                if let Some(r) = &self.receipt {
                    let existing = r.get("existing").and_then(Value::as_bool).unwrap_or(false);
                    let text = if existing {
                        t("You already reported this. Your earlier report is still being handled.")
                    } else {
                        t("Thanks. Your report was sent to Zrzur Trust & Safety.")
                    };
                    let reference = r
                        .get("reference")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned();
                    let status =
                        receipt_label(r.get("status").and_then(Value::as_str).unwrap_or_default());
                    stack = stack
                        .child(self.notice(cx, false, text.into_owned()))
                        .child(self.summary(
                            cx,
                            vec![
                                (t("Reference").into_owned(), reference),
                                (t("Status").into_owned(), status),
                            ],
                        ))
                        .child(div().child(crate::ui::dir_text::says(t(
                            "You can follow it under Settings → Reports & standing.",
                        ))));
                }
            }
        }

        let actions: Vec<Action> = match self.step {
            Step::Reason => vec![Action::cancel().variant(ActionVariant::Secondary)],
            Step::Sub => vec![
                Action::new(t("Back").into_owned())
                    .variant(ActionVariant::Secondary)
                    .on_click(act(&me, Self::back)),
                Action::new(t("Skip").into_owned())
                    .variant(ActionVariant::Text)
                    .on_click(act(&me, Self::skip)),
            ],
            Step::Details => vec![
                Action::new(t("Back").into_owned())
                    .variant(ActionVariant::Secondary)
                    .on_click(act(&me, Self::back)),
                Action::new(t("Next").into_owned())
                    .variant(ActionVariant::Primary)
                    .disabled(!self.description_ok(cx))
                    .on_click(act(&me, Self::next)),
            ],
            Step::Review => vec![
                Action::new(t("Back").into_owned())
                    .variant(ActionVariant::Secondary)
                    .disabled(self.busy)
                    .on_click(act(&me, Self::back)),
                Action::new(t("Send report").into_owned())
                    .variant(ActionVariant::Destructive)
                    .loading(self.busy)
                    .on_click(act(&me, Self::send)),
            ],
            Step::Done => {
                let state = self.state.clone();
                vec![
                    Action::new(t("My reports").into_owned())
                        .variant(ActionVariant::Secondary)
                        .on_click(move |window, cx| {
                            window.close_dialog(cx);
                            state.update(cx, |s, cx| {
                                s.open_settings(
                                    crate::state::SettingsTarget::User("reports".into()),
                                    cx,
                                )
                            });
                        }),
                    Action::new(t("Done").into_owned()).variant(ActionVariant::Primary),
                ]
            }
        };
        Frame::new("report-content")
            .title(self.title())
            .error(self.error.clone())
            .child(stack)
            .actions(actions)
    }
}

// ------------------------------------------------------------- dev

/// `modal kick @ <user>`, `ban @ <user>`, `ban-non-member @ <user>`,
/// `timeout @ <user>`, `remove-timeout @ <user>`, `remove-member . <user>`,
/// `report <kind> <id> [message]`.
pub fn dev_modal(
    name: &str,
    args: &[String],
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
) -> bool {
    let a = |i: usize| args.get(i).cloned().unwrap_or_default();
    match name {
        "kick" | "kick-member" => {
            open_kick_member(window, cx, state, &a(0), &a(1));
        }
        "ban" | "ban-member" => {
            open_ban_member(window, cx, state, &a(0), &a(1));
        }
        "ban-non-member" => {
            open_ban_non_member(window, cx, state, &a(0), &a(1));
        }
        "timeout" | "timeout-member" => {
            open_timeout_member(window, cx, state, &a(0), &a(1));
        }
        "remove-timeout" => {
            open_remove_timeout(window, cx, state, &a(0), &a(1));
        }
        "remove-member" => {
            open_remove_member(window, cx, state, &a(0), &a(1));
        }
        "report" | "report-content" => {
            let spec =
                ReportTarget::from_store(state.read(cx), &a(0), &a(1), args.get(2).cloned(), None);
            open_report_content(window, cx, state, spec);
        }
        _ => return false,
    }
    true
}

//! (lane dlgsrv) Account dialogs of `components/modal/modals`, 1:1:
//! `AddFriend`, `CustomStatus`, `EditUsername`, `EditEmail`, `EditPassword`,
//! `MFAFlow` (the ticket every sensitive action asks for first),
//! `MFAEnableTOTP`, `MFARecovery`, `E2eeUnlock` (layout; encryption itself
//! comes with the security release), `RenameSession`, `SignOutSessions`,
//! `SwitchAccounts` and `SignedOut`.
//!
//! Each dialog draws itself with the shared [`Frame`] (the web's
//! `Dialog.tsx`); `open_<name>` opens it. Development commands:
//! `modal add-friend | custom-status | edit-username | edit-email |
//! edit-password | mfa-flow | mfa-totp | mfa-recovery | e2ee-unlock |
//! rename-session <id> | sign-out-sessions [<id>|current] | switch-accounts |
//! signed-out`, then `dlg type <text>` / `dlg type2 <text>` / `dlg type3
//! <text>` / `dlg pick <n>` / `dlg ok` for the dialog on top.

#[allow(unused_imports)]
use crate::ui::kit::select::{SelectItem, SelectMenu}; // (lane controls) the app's one select
use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, Focusable as _, FontWeight, HighlightStyle,
    Hsla, InteractiveElement, IntoElement, ParentElement, Render, SharedString,
    StatefulInteractiveElement, Styled, Subscription, Window, canvas, deferred, div, img,
    prelude::FluentBuilder, px,
};
use gpui_component::{
    Icon, WindowExt as _,
    input::{Input, InputEvent, InputState},
    v_flex,
};
use gpui_kit_assets::IconName as L;
use zrzur_core::models as v0;
use zrzur_i18n::t;

use super::frame::{self, Action, ActionVariant, Frame, Size};
use super::kit;
use crate::state::AppState;
use crate::ui::emoji_picker::{EmojiPicker, Pick, PickerEvent};
use crate::ui::settings::parts;
use crate::ui::{arg, colors, tf};

// ------------------------------------------------------------- shared

/// `Column gap="lg"`: 15 between children.
fn column_lg() -> gpui::Div {
    v_flex().w_full().gap(px(15.))
}

/// A text box: the web's `createFormControl(value)`.
fn input(
    window: &mut Window,
    cx: &mut App,
    value: &str,
    placeholder: Option<String>,
    masked: bool,
) -> Entity<InputState> {
    cx.new(|cx| {
        let mut s = InputState::new(window, cx)
            .default_value(value.to_owned())
            .masked(masked);
        if let Some(p) = placeholder {
            s = s.placeholder(p);
        }
        s
    })
}

/// Re-renders on typing; Enter runs `enter` (`Form2.enterSubmits`).
fn watch<V: 'static>(
    window: &mut Window,
    cx: &mut Context<V>,
    input: &Entity<InputState>,
    enter: fn(&mut V, &mut Window, &mut Context<V>),
) -> Subscription {
    cx.subscribe_in(
        input,
        window,
        move |this, _, ev: &InputEvent, window, cx| match ev {
            InputEvent::PressEnter { .. } => enter(this, window, cx),
            InputEvent::Change => cx.notify(),
            _ => {}
        },
    )
}

fn value(input: &Entity<InputState>, cx: &App) -> String {
    input.read(cx).value().to_string()
}

fn set_value(input: &Entity<InputState>, text: &str, window: &mut Window, cx: &mut App) {
    input.update(cx, |s, cx| s.set_value(text.to_owned(), window, cx));
}

/// The web `TextField`'s `error`: the field turns red and the words go under it.
fn with_error(field: AnyElement, error: Option<String>, cx: &App) -> AnyElement {
    let p = colors(cx);
    match error {
        None => field,
        Some(e) => v_flex()
            .w_full()
            .gap(px(6.))
            .child(field)
            .child(
                div()
                    .text_size(px(12.))
                    .line_height(px(16.))
                    .text_color(p.error)
                    .child(crate::ui::dir_text::says(e)),
            )
            .into_any_element(),
    }
}

/// A Lingui message whose `<0>…</0>` part is the web's
/// `<strong style="color: var(--z-fg-primary)">`.
fn rich(id: &'static str, message: &str, strong: Hsla) -> AnyElement {
    use zrzur_i18n::RichNode;
    fn walk(nodes: &[RichNode], out: &mut String, marks: &mut Vec<std::ops::Range<usize>>) {
        for n in nodes {
            match n {
                RichNode::Text(t) => out.push_str(t),
                RichNode::Element {
                    index,
                    children,
                    self_closing,
                } => {
                    if *self_closing {
                        out.push('\n');
                        continue;
                    }
                    let start = out.len();
                    walk(children, out, marks);
                    if *index == 0 && out.len() > start {
                        marks.push(start..out.len());
                    }
                }
            }
        }
    }
    let mut text = String::new();
    let mut marks = Vec::new();
    walk(&zrzur_i18n::parse_rich(message), &mut text, &mut marks);
    let style = HighlightStyle {
        color: Some(strong),
        font_weight: Some(FontWeight::BOLD),
        ..Default::default()
    };
    crate::ui::bidi_text::BidiText::new(id, text)
        .highlights(marks.into_iter().map(|r| (r, style)).collect())
        .into_any_element()
}

/// The server's error type (`OfficialAccount`, `UnknownUser`, `InvalidSession`).
fn kind_is(e: &zrzur_core::ApiError, kind: &str) -> bool {
    e.kind().as_deref() == Some(kind)
}

/// Spaces and line breaks of a typed or pasted code never count
/// (`normaliseMfaResponse`).
fn compact(code: &str) -> String {
    code.chars().filter(|c| !c.is_whitespace()).collect()
}

/// Points development commands at a dialog without keeping it alive (these
/// dialogs act when released: closing one cancels its flow).
fn dev_weak<V: 'static>(
    cx: &mut App,
    view: &Entity<V>,
    f: fn(&mut V, &str, &str, &mut Window, &mut Context<V>),
) {
    let weak = view.downgrade();
    super::set_dev_target(cx, move |cmd, a, window, cx| {
        if let Some(view) = weak.upgrade() {
            view.update(cx, |v, cx| f(v, cmd, a, window, cx));
        }
    });
}

/// Runs `f` with the window once the dialog view is released (closed by
/// Escape, X or the backdrop): the web's `onClose` for a flow that waits.
fn when_released<V: 'static, T: 'static>(
    window: &Window,
    cx: &mut Context<V>,
    pending: Rc<RefCell<Option<Box<dyn FnOnce(T, &mut Window, &mut App)>>>>,
    value: T,
) {
    let handle = window.window_handle();
    let value = RefCell::new(Some(value));
    cx.on_release(move |_, cx| {
        let (Some(cb), Some(v)) = (pending.borrow_mut().take(), value.borrow_mut().take()) else {
            return;
        };
        cx.defer(move |cx| {
            let _ = handle.update(cx, |_, window, cx| cb(v, window, cx));
        });
    })
    .detach();
}

// ------------------------------------------------------------ AddFriend

/// `AddFriendModal`: a request by username.
pub fn open_add_friend(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
) -> Entity<AddFriend> {
    let view = cx.new(|cx| AddFriend::new(state.clone(), window, cx));
    frame::open(window, cx, Size::Sm, false, view.clone());
    view.read(cx)
        .username
        .clone()
        .update(cx, |s, cx| s.focus(window, cx));
    super::dev_view(cx, &view, AddFriend::dev);
    view
}

pub struct AddFriend {
    state: Entity<AppState>,
    username: Entity<InputState>,
    pending: bool,
    refused: Option<String>,
    error: Option<String>,
    _subs: Vec<Subscription>,
}

impl AddFriend {
    fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let username = input(window, cx, "", Some(t("username").into_owned()), false);
        let subs = vec![watch(window, cx, &username, Self::submit)];
        Self {
            state,
            username,
            pending: false,
            refused: None,
            error: None,
            _subs: subs,
        }
    }

    fn dev(&mut self, cmd: &str, a: &str, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            "type" => set_value(&self.username, a, window, cx),
            "ok" => self.submit(window, cx),
            _ => {}
        }
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let username = value(&self.username, cx);
        if self.pending || username.is_empty() {
            return;
        }
        self.refused = None;
        self.error = None;
        self.pending = true;
        cx.notify();
        super::call(
            &self.state,
            window,
            cx,
            move |api| async move {
                match api.send_friend_request(&username).await {
                    Ok(_) => Ok(true),
                    Err(e) if kind_is(&e, "OfficialAccount") => Ok(false),
                    Err(e) => Err(e),
                }
            },
            |this: &mut Self, r, window, cx| {
                this.pending = false;
                match r {
                    Ok(true) => window.close_dialog(cx),
                    Ok(false) => {
                        this.refused = Some(
                            t("This is an official Zrzur account. It can't be added.").into_owned(),
                        )
                    }
                    // the web's `showError`
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }
}

impl Render for AddFriend {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::ui::stream_privacy::private(
            crate::ui::stream_privacy::Private::Conversations,
            window,
        );
        let can = !value(&self.username, cx).is_empty();
        let weak = cx.entity().downgrade();
        Frame::new("add-friend")
            .title(t("Add a new friend").into_owned())
            .action(Action::cancel())
            .action(
                Action::new(t("Send request").into_owned())
                    .disabled(!can)
                    .on_click(move |window, cx| {
                        weak.update(cx, |v, cx| v.submit(window, cx)).ok();
                    }),
            )
            .disabled(self.pending)
            .error(self.refused.clone().or(self.error.clone()))
            .child(
                kit::field("add-friend-username", &self.username)
                    .ltr()
                    .label(t("Username").into_owned())
                    .helper(t("Usernames use Latin letters (a-z), numbers, _ and .").into_owned())
                    .render(window, cx),
            )
    }
}

// --------------------------------------------------------- CustomStatus

/// `StatusExpiry` plus "keep the one already set".
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Expiry {
    Keep,
    Never,
    M30,
    H1,
    H4,
    Today,
}

const EXPIRIES: [Expiry; 5] = [
    Expiry::Never,
    Expiry::M30,
    Expiry::H1,
    Expiry::H4,
    Expiry::Today,
];

/// `statusExpiresAt`: when a status set now with this choice runs out
/// ("today" is the next local midnight, at least a minute away).
fn expires_at(
    choice: Expiry,
    now: chrono::DateTime<chrono::Local>,
) -> Option<chrono::DateTime<chrono::Local>> {
    use chrono::{Duration, TimeZone};
    match choice {
        Expiry::M30 => Some(now + Duration::minutes(30)),
        Expiry::H1 => Some(now + Duration::minutes(60)),
        Expiry::H4 => Some(now + Duration::minutes(240)),
        Expiry::Today => {
            let midnight = (now.date_naive() + chrono::Days::new(1)).and_hms_opt(0, 0, 0)?;
            let midnight = chrono::Local.from_local_datetime(&midnight).earliest()?;
            Some(midnight.max(now + Duration::minutes(1)))
        }
        Expiry::Keep | Expiry::Never => None,
    }
}

/// `customStatusPatch`: text, emoji and expiry go together and always
/// replace the old ones; nothing at all clears the status.
fn status_patch(
    text: &str,
    emoji: Option<&str>,
    choice: Expiry,
    kept: Option<i64>,
) -> serde_json::Value {
    let value = text.trim();
    let emoji = emoji.filter(|e| !e.is_empty());
    if value.is_empty() && emoji.is_none() {
        return serde_json::json!({ "remove": ["StatusText"] });
    }
    let mut status = serde_json::Map::new();
    if !value.is_empty() {
        status.insert("text".into(), value.into());
    }
    if let Some(e) = emoji {
        status.insert("emoji".into(), e.into());
    }
    let now = chrono::Local::now();
    let kept = kept
        .filter(|ms| *ms > now.timestamp_millis())
        .and_then(chrono::DateTime::from_timestamp_millis);
    let at = match (choice, kept) {
        (Expiry::Keep, Some(k)) => Some(k),
        _ => expires_at(choice, now).map(|d| d.with_timezone(&chrono::Utc)),
    };
    if let Some(at) = at {
        status.insert(
            "expires_at".into(),
            at.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
                .into(),
        );
    }
    serde_json::json!({ "status": status, "remove": ["StatusText"] })
}

/// `CustomStatusModal`: an optional emoji, the text, and when it clears.
pub fn open_custom_status(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
) -> Entity<CustomStatus> {
    let view = cx.new(|cx| CustomStatus::new(state.clone(), window, cx));
    frame::open(window, cx, Size::Sm, false, view.clone());
    view.read(cx)
        .text
        .clone()
        .update(cx, |s, cx| s.focus(window, cx));
    super::dev_view(cx, &view, CustomStatus::dev);
    view
}

pub struct CustomStatus {
    state: Entity<AppState>,
    text: Entity<InputState>,
    emoji: Option<String>,
    /// the expiry already set (ms), kept unless another choice is made
    kept: Option<i64>,
    expiry: Expiry,
    saving: bool,
    error: Option<String>,
    picker: Option<(Entity<EmojiPicker>, Subscription)>,
    _subs: Vec<Subscription>,
}

impl CustomStatus {
    fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        // a snapshot on open: presence events must not replace a draft
        let status = state.read(cx).store.me().and_then(|u| u.status.clone());
        let text = input(
            window,
            cx,
            status
                .as_ref()
                .and_then(|s| s.text.as_deref())
                .unwrap_or_default(),
            None,
            false,
        );
        #[allow(deprecated)]
        let kept = status
            .as_ref()
            .and_then(|s| s.expires_at.as_ref())
            .map(|t| t.to_unix_timestamp_ms());
        let subs = vec![watch(window, cx, &text, Self::save)];
        Self {
            state,
            text,
            emoji: status.and_then(|s| s.emoji),
            kept,
            expiry: if kept.is_some() {
                Expiry::Keep
            } else {
                Expiry::Never
            },
            saving: false,
            error: None,
            picker: None,
            _subs: subs,
        }
    }

    fn dev(&mut self, cmd: &str, a: &str, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            "type" => set_value(&self.text, a, window, cx),
            "emoji" => self.emoji = Some(a.to_owned()).filter(|e| !e.is_empty()),
            "picker" => self.toggle_picker(window, cx),
            "expiry" => {
                self.expiry = match a {
                    "keep" if self.kept.is_some() => Expiry::Keep,
                    "30m" => Expiry::M30,
                    "1h" => Expiry::H1,
                    "4h" => Expiry::H4,
                    "today" => Expiry::Today,
                    _ => Expiry::Never,
                }
            }
            "ok" => self.save(window, cx),
            _ => {}
        }
        cx.notify();
    }

    fn valid(&self, cx: &App) -> bool {
        value(&self.text, cx).chars().count() <= 128
    }

    /// The time alone today, the day and time when it ends on another day.
    fn kept_time(&self) -> String {
        let Some(ms) = self.kept else {
            return String::new();
        };
        let unix = ms / 1000;
        let at = chrono::DateTime::from_timestamp(unix, 0).map(|d| d.with_timezone(&chrono::Local));
        let today = at.is_some_and(|d| d.date_naive() == chrono::Local::now().date_naive());
        let style = if today {
            zrzur_markdown::TimestampStyle::ShortTime
        } else {
            zrzur_markdown::TimestampStyle::ShortDateTime
        };
        crate::ui::time::timestamp(unix, style)
    }

    fn label(&self, choice: Expiry) -> String {
        match choice {
            Expiry::Keep => tf("Keep: until {0}", &[arg(self.kept_time())]),
            Expiry::M30 => t("30 minutes").into_owned(),
            Expiry::H1 => t("1 hour").into_owned(),
            Expiry::H4 => t("4 hours").into_owned(),
            Expiry::Today => t("Today").into_owned(),
            Expiry::Never => t("Never").into_owned(),
        }
    }

    fn toggle_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.picker.take().is_some() {
            cx.notify();
            return;
        }
        let state = self.state.clone();
        let picker = cx.new(|cx| EmojiPicker::new(state, window, cx));
        let sub = cx.subscribe_in(
            &picker,
            window,
            |this: &mut Self, _, ev: &PickerEvent, _, cx| {
                if let PickerEvent::Picked(pick) = ev {
                    // `tagEmojiFromPicker`: a custom emoji by its id, else the character
                    this.emoji = Some(match pick {
                        Pick::Custom { id, .. } => id.clone(),
                        Pick::Unicode(c) => (*c).to_owned(),
                    });
                }
                // closeOnPick
                this.picker = None;
                cx.notify();
            },
        );
        self.picker = Some((picker, sub));
        cx.notify();
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.saving || !self.valid(cx) || self.state.read(cx).store.me().is_none() {
            return;
        }
        let patch = status_patch(
            &value(&self.text, cx),
            self.emoji.as_deref(),
            self.expiry,
            self.kept,
        );
        let Ok(body) = serde_json::from_value::<v0::DataEditUser>(patch.clone()) else {
            return;
        };
        self.saving = true;
        self.error = None;
        cx.notify();
        // (lane people) the new status shows at once everywhere (optimistic)
        let before = self.state.update(cx, |s, cx| {
            let b = crate::ui::people::apply_my_status(s, &patch);
            cx.notify();
            b
        });
        // rate limits are retried inside the client (`writeStatusWithRetry`)
        super::call(
            &self.state,
            window,
            cx,
            move |api| async move { api.edit_me(&body).await },
            move |this: &mut Self, r, window, cx| {
                this.saving = false;
                match r {
                    // the server's answer is the truth: kept at once, not
                    // only when the socket echoes it
                    Ok(user) => {
                        this.state.update(cx, |s, cx| {
                            s.store.upsert_user(user);
                            cx.notify();
                        });
                        window.close_dialog(cx)
                    }
                    Err(e) => {
                        this.state.update(cx, |s, cx| {
                            crate::ui::people::restore_me(s, before.clone());
                            cx.notify();
                        });
                        this.error = Some(if e.is_empty() {
                            t("Couldn't update your status. Please try again.").into_owned()
                        } else {
                            e
                        })
                    }
                }
                cx.notify();
            },
        );
    }

    /// The emoji as `<Emoji>` draws it: a custom one as its picture.
    fn emoji_el(&self, cx: &App) -> AnyElement {
        let Some(e) = &self.emoji else {
            return Icon::new(L::FaceSlightlySmiling)
                .size(px(20.))
                .into_any_element();
        };
        let custom = e.len() == 26 && e.chars().all(|c| c.is_ascii_alphanumeric());
        let files = self
            .state
            .read(cx)
            .config
            .as_ref()
            .and_then(|c| c.files_url());
        match (custom, files) {
            (true, Some(base)) => img(SharedString::from(format!("{base}/emojis/{e}")))
                .size(px(20.))
                .into_any_element(),
            _ => crate::ui::emoji_box::unicode(e, 20.),
        }
    }
}

impl Render for CustomStatus {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let weak = cx.entity().downgrade();
        let saving = self.saving;
        let mut choices = vec![];
        if self.kept.is_some() {
            choices.push(Expiry::Keep);
        }
        choices.extend(EXPIRIES);
        let labels: Vec<(Expiry, String)> = choices.iter().map(|c| (*c, self.label(*c))).collect();
        let current = self.label(self.expiry);
        let selected = self.expiry;
        let has_emoji = self.emoji.is_some();
        // the box's inside, less the 40px emoji button (and the 32px
        // remove button) with their 8px gaps
        let select_w = super::event_parts::INNER;

        // IconButton variant="outlined" size="sm": 40 round, 1px outline
        let w1 = weak.clone();
        let hover = p.hover;
        let fg = p.fg_primary;
        let emoji_button = div()
            .relative()
            .flex_none()
            .child(
                div()
                    .id("status-emoji")
                    .size(px(44.))
                    .rounded(px(crate::ui::kit::shape::button()))
                    .flex()
                    .items_center()
                    .justify_center()
                    .border_1()
                    .border_color(p.fg_primary.opacity(0.16))
                    // the field's own ground: white emoji were lost on a white window
                    .bg(p.field)
                    .text_color(p.fg_secondary)
                    .when(!saving, |d| {
                        d.cursor_pointer()
                            .hover(move |d| d.bg(hover).text_color(fg))
                            .on_click(move |_, window, cx| {
                                w1.update(cx, |v, cx| v.toggle_picker(window, cx)).ok();
                            })
                    })
                    .child(self.emoji_el(cx)),
            )
            .when_some(
                self.picker.as_ref().map(|(pk, _)| pk.clone()),
                |d, picker| {
                    // placement bottom-start
                    let rtl = crate::ui::is_rtl();
                    d.child(
                        deferred(
                            div()
                                .absolute()
                                .top_full()
                                .mt_2()
                                .when(rtl, |d| d.right_0())
                                .when(!rtl, |d| d.left_0())
                                .child(picker),
                        )
                        // over a dialog (its surface is a deferred layer at 100) and under menus (200):
                        // at 1 the list opened beneath the dialog, unseen (Maher 2026-12-20, invite dialog)
                        .with_priority(150),
                    )
                },
            );
        let w2 = weak.clone();
        let remove = has_emoji.then(|| {
            parts::toolbar_button(&p, "status-emoji-remove", L::X, 16.).when(!saving, |d| {
                d.on_click(move |_, _, cx| {
                    w2.update(cx, |v, cx| {
                        v.emoji = None;
                        cx.notify();
                    })
                    .ok();
                })
            })
        });
        let w3 = weak.clone();
        let select = frame::select_field(
            &p,
            "status-expiry",
            Some(t("Clear after").into_owned().into()),
            current,
            select_w,
            move |mut menu, _, _| {
                for (choice, label) in labels.clone() {
                    let w = w3.clone();
                    menu = menu.item(SelectItem::new(label).checked(choice == selected).on_click(
                        move |_, _, cx| {
                            w.update(cx, |v, cx| {
                                v.expiry = choice;
                                cx.notify();
                            })
                            .ok();
                        },
                    ));
                }
                menu
            },
        );
        let w4 = weak.clone();
        let save_label = if saving { t("Saving…") } else { t("Save") }.into_owned();
        Frame::new("custom-status")
            .title(t("Set your status").into_owned())
            .action(Action::cancel())
            .action(
                Action::new(save_label)
                    .disabled(saving || !self.valid(cx))
                    .on_click(move |window, cx| {
                        w4.update(cx, |v, cx| v.save(window, cx)).ok();
                    }),
            )
            .child(
                frame::column()
                    .gap(px(16.))
                    // the emoji beside the words it stands before, then how
                    // long it stays on a line of its own
                    .child(
                        parts::hrow()
                            .w_full()
                            .min_w_0()
                            .items_end()
                            .gap(px(8.))
                            .when(saving, |d| d.opacity(0.5))
                            .child(emoji_button)
                            .child(
                                div().flex_1().min_w_0().child(
                                    kit::field("status-text", &self.text)
                                        .label(t("Custom status").into_owned())
                                        .counter(128)
                                        .disabled(saving)
                                        .render(window, cx),
                                ),
                            )
                            .children(remove),
                    )
                    .child(select),
            )
            .when_some(self.error.clone(), |f, e| {
                f.child(
                    div()
                        .mt(px(12.))
                        .text_size(px(12.))
                        .line_height(px(16.))
                        .text_color(p.error)
                        .child(e),
                )
            })
    }
}

// --------------------------------------------------------- EditUsername

/// `usernameProblem`: the server's rule (Latin letters, digits, `_` and
/// `.`, 2 to 32, no two dots, not a kept name), shared with the onboarding.
use super::switcher::username_problem;

/// `EditUsernameModal`: a username that is this account's alone, with the
/// current password.
pub fn open_edit_username(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
) -> Entity<EditUsername> {
    let view = cx.new(|cx| EditUsername::new(state.clone(), window, cx));
    frame::open(window, cx, Size::Md, true, view.clone());
    super::dev_view(cx, &view, EditUsername::dev);
    view
}

pub struct EditUsername {
    state: Entity<AppState>,
    current: String,
    /// the handle shown while the old number tag is still there
    handle: String,
    had_old_tag: bool,
    username: Entity<InputState>,
    password: Entity<InputState>,
    loading: bool,
    error: Option<String>,
    _subs: Vec<Subscription>,
}

impl EditUsername {
    fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (current, tag) = state
            .read(cx)
            .store
            .me()
            .map(|u| (u.username.clone(), u.discriminator.clone()))
            .unwrap_or_default();
        let had_old_tag = !tag.is_empty() && tag != "0000";
        let handle = if had_old_tag {
            format!("{current}#{tag}")
        } else {
            current.clone()
        };
        let username = input(window, cx, &current, None, false);
        let password = input(window, cx, "", None, true);
        let subs = vec![
            watch(window, cx, &username, Self::submit),
            watch(window, cx, &password, Self::submit),
        ];
        Self {
            state,
            current,
            handle,
            had_old_tag,
            username,
            password,
            loading: false,
            error: None,
            _subs: subs,
        }
    }

    fn dev(&mut self, cmd: &str, a: &str, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            "type" => set_value(&self.username, a, window, cx),
            "type2" => set_value(&self.password, a, window, cx),
            "ok" => self.submit(window, cx),
            _ => {}
        }
    }

    fn typed(&self, cx: &App) -> String {
        value(&self.username, cx).trim().to_owned()
    }

    fn username_error(&self, cx: &App) -> Option<String> {
        let v = self.typed(cx);
        // isDirty: only once it differs from what was there; a name kept from
        // before the number tags went (perhaps not in Latin letters) is
        // checked as it stands, since saving it is allowed
        if v.is_empty() || (value(&self.username, cx) == self.current && !self.had_old_tag) {
            return None;
        }
        username_problem(&v)
    }

    fn can_submit(&self, cx: &App) -> bool {
        let v = self.typed(cx);
        !self.loading
            && self.username_error(cx).is_none()
            && v.chars().count() >= 2
            && (self.had_old_tag || v != self.current)
            && !value(&self.password, cx).is_empty()
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_submit(cx) {
            return;
        }
        let (username, password) = (self.typed(cx), value(&self.password, cx));
        self.error = None;
        self.loading = true;
        cx.notify();
        super::call(
            &self.state,
            window,
            cx,
            move |api| async move { api.change_username(&username, &password).await },
            |this: &mut Self, r, window, cx| {
                this.loading = false;
                match r {
                    Ok(_) => window.close_dialog(cx),
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }
}

impl Render for EditUsername {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::ui::stream_privacy::private(crate::ui::stream_privacy::Private::Details, window);
        let p = colors(cx);
        let weak = cx.entity().downgrade();
        let title = if self.had_old_tag {
            t("Choose your username")
        } else {
            t("Change your username")
        };
        let error = self.username_error(cx);
        let mut field = kit::field("edit-username", &self.username)
            .ltr()
            .label(t("Username").into_owned())
            .counter(32)
            .invalid(error.is_some());
        if error.is_none() {
            field = field.helper(
                t("Latin letters (a-z), numbers, _ and . (2 to 32). You can change it twice a day.")
                    .into_owned(),
            );
        }
        Frame::new("edit-username")
            .title(title.into_owned())
            .when(self.had_old_tag, |f| {
                let msg = zrzur_i18n::t_args(
                    "Usernames no longer have a number tag. Choose a username that will be yours alone; you can keep <0>{currentUsername}</0> if nobody has taken it. Until then you stay <1>{0}</1>.",
                    &[("currentUsername", arg(self.current.clone())), ("0", arg(self.handle.clone()))],
                );
                f.description_el(rich("edit-username-desc", &msg, p.fg_primary))
            })
            .error(self.error.clone())
            .action(Action::cancel())
            .action(
                Action::new(t("Save username").into_owned())
                    .disabled(!self.can_submit(cx))
                    .loading(self.loading)
                    .on_click(move |window, cx| {
                        weak.update(cx, |v, cx| v.submit(window, cx)).ok();
                    }),
            )
            .child(
                column_lg().child(with_error(field.render(window, cx), error, cx)).child(
                    kit::field("edit-username-password", &self.password)
                        .label(t("Current password").into_owned())
                        .password()
                        .render(window, cx),
                ),
            )
    }
}

// ------------------------------------------------------------ EditEmail

/// `RE_EMAIL = /^[^\s@]+@[^\s@]+$/`
fn valid_email(s: &str) -> bool {
    let mut parts = s.split('@');
    let (Some(a), Some(b), None) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    !a.is_empty() && !b.is_empty() && !s.chars().any(char::is_whitespace)
}

/// `EditEmailModal`: a new login email with the current password (and the
/// MFA ticket when an authenticator is on).
pub fn open_edit_email(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
) -> Entity<EditEmail> {
    let view = cx.new(|cx| EditEmail::new(state.clone(), window, cx));
    frame::open(window, cx, Size::Md, true, view.clone());
    super::dev_view(cx, &view, EditEmail::dev);
    view
}

pub struct EditEmail {
    state: Entity<AppState>,
    email: Entity<InputState>,
    password: Entity<InputState>,
    loading: bool,
    error: Option<String>,
    sent_to: Option<String>,
    _subs: Vec<Subscription>,
}

impl EditEmail {
    fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let email = input(
            window,
            cx,
            "",
            Some(t("name@example.com").into_owned()),
            false,
        );
        let password = input(window, cx, "", None, true);
        let subs = vec![
            watch(window, cx, &email, Self::submit),
            watch(window, cx, &password, Self::submit),
        ];
        Self {
            state,
            email,
            password,
            loading: false,
            error: None,
            sent_to: None,
            _subs: subs,
        }
    }

    fn dev(&mut self, cmd: &str, a: &str, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            "type" => set_value(&self.email, a, window, cx),
            "type2" => set_value(&self.password, a, window, cx),
            // the page after sending, without sending
            "sent" => self.sent_to = Some(a.to_owned()),
            "ok" => self.submit(window, cx),
            _ => {}
        }
        cx.notify();
    }

    fn typed(&self, cx: &App) -> String {
        value(&self.email, cx).trim().to_owned()
    }

    fn email_error(&self, cx: &App) -> Option<String> {
        let e = self.typed(cx);
        (!e.is_empty() && !valid_email(&e)).then(|| t("Enter a valid email address.").into_owned())
    }

    fn can_submit(&self, cx: &App) -> bool {
        !self.loading && valid_email(&self.typed(cx)) && !value(&self.password, cx).is_empty()
    }

    /// Servers without email delivery apply the change at once.
    fn verifies_by_email(&self, cx: &App) -> bool {
        self.state
            .read(cx)
            .config
            .as_ref()
            .and_then(|c| c.features.get("email"))
            .and_then(|v| v.as_bool())
            .unwrap_or(true)
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_submit(cx) || self.sent_to.is_some() {
            return;
        }
        self.error = None;
        self.loading = true;
        cx.notify();
        super::call(
            &self.state,
            window,
            cx,
            |api| async move { api.mfa_status().await },
            |this: &mut Self, r, window, cx| {
                match r {
                    Ok(mfa) if mfa.totp_mfa => {
                        let weak = cx.entity().downgrade();
                        let state = this.state.clone();
                        open_mfa_flow(window, cx, &state, move |ticket, window, cx| {
                            weak.update(cx, |v, cx| match ticket {
                                Some(ticket) => v.change(Some(ticket), window, cx),
                                // the MFA flow was cancelled
                                None => {
                                    v.loading = false;
                                    cx.notify();
                                }
                            })
                            .ok();
                        });
                    }
                    Ok(_) => this.change(None, window, cx),
                    Err(e) => {
                        this.loading = false;
                        this.error = Some(e);
                        cx.notify();
                    }
                }
            },
        );
    }

    fn change(&mut self, ticket: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let email = self.typed(cx);
        let data = v0::DataChangeEmail {
            email: email.clone(),
            current_password: value(&self.password, cx),
        };
        super::call(
            &self.state,
            window,
            cx,
            move |api| async move { api.change_email_with(&data, ticket.as_deref()).await },
            move |this: &mut Self, r, _, cx| {
                this.loading = false;
                match r {
                    Ok(()) => this.sent_to = Some(email),
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }
}

impl Render for EditEmail {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::ui::stream_privacy::private(crate::ui::stream_privacy::Private::Details, window);
        let p = colors(cx);
        let weak = cx.entity().downgrade();
        let f = Frame::new("edit-email").error(self.error.clone());
        match self.sent_to.clone() {
            Some(sent) => {
                let body = if self.verifies_by_email(cx) {
                    let msg = tf(
                        "We sent a confirmation link to <0>{0}</0>. Your login email changes once you open it.",
                        &[arg(sent)],
                    );
                    rich("edit-email-sent", &msg, p.fg_primary)
                } else {
                    div()
                        .child(t("Your login email has been changed.").into_owned())
                        .into_any_element()
                };
                f.title(t("Check your inbox").into_owned())
                    .action(Action::new(t("Done").into_owned()))
                    .child(body)
            }
            None => {
                let error = self.email_error(cx);
                f.title(t("Change your email").into_owned())
                    .description(
                        t("You sign in with this address and we use it for account security notices. Enter your current password to confirm.")
                            .into_owned(),
                    )
                    .action(Action::cancel())
                    .action(
                        Action::new(t("Change email").into_owned())
                            .disabled(!self.can_submit(cx))
                            .loading(self.loading)
                            .on_click(move |window, cx| {
                                weak.update(cx, |v, cx| v.submit(window, cx)).ok();
                            }),
                    )
                    .child(
                        column_lg()
                            .child(with_error(
                                kit::field("edit-email", &self.email)
                                    .label(t("New email address").into_owned())
                                    .invalid(error.is_some())
                                    .render(window, cx),
                                error,
                                cx,
                            ))
                            .child(
                                kit::field("edit-email-password", &self.password)
                                    .label(t("Current password").into_owned())
                                    .password()
                                    .render(window, cx),
                            ),
                    )
            }
        }
    }
}

// --------------------------------------------------------- EditPassword

/// `EditPasswordModal`: strength rules stay on the server; the only check
/// here is that the confirmation matches.
pub fn open_edit_password(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
) -> Entity<EditPassword> {
    let view = cx.new(|cx| EditPassword::new(state.clone(), window, cx));
    frame::open(window, cx, Size::Md, true, view.clone());
    super::dev_view(cx, &view, EditPassword::dev);
    view
}

pub struct EditPassword {
    state: Entity<AppState>,
    current: Entity<InputState>,
    password: Entity<InputState>,
    confirm: Entity<InputState>,
    loading: bool,
    error: Option<String>,
    _subs: Vec<Subscription>,
}

impl EditPassword {
    fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let current = input(window, cx, "", None, true);
        let password = input(window, cx, "", None, true);
        let confirm = input(window, cx, "", None, true);
        let subs = vec![
            watch(window, cx, &current, Self::submit),
            watch(window, cx, &password, Self::submit),
            watch(window, cx, &confirm, Self::submit),
        ];
        Self {
            state,
            current,
            password,
            confirm,
            loading: false,
            error: None,
            _subs: subs,
        }
    }

    fn dev(&mut self, cmd: &str, a: &str, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            "type" => set_value(&self.current, a, window, cx),
            "type2" => set_value(&self.password, a, window, cx),
            "type3" => set_value(&self.confirm, a, window, cx),
            "ok" => self.submit(window, cx),
            _ => {}
        }
    }

    fn mismatch(&self, cx: &App) -> bool {
        let c = value(&self.confirm, cx);
        !c.is_empty() && c != value(&self.password, cx)
    }

    fn can_submit(&self, cx: &App) -> bool {
        let p = value(&self.password, cx);
        !self.loading
            && !value(&self.current, cx).is_empty()
            && !p.is_empty()
            && value(&self.confirm, cx) == p
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_submit(cx) {
            return;
        }
        let data = v0::DataChangePassword {
            password: value(&self.password, cx),
            current_password: value(&self.current, cx),
        };
        self.error = None;
        self.loading = true;
        cx.notify();
        super::call(
            &self.state,
            window,
            cx,
            move |api| async move { api.change_password_plain(&data).await },
            |this: &mut Self, r, window, cx| {
                this.loading = false;
                match r {
                    Ok(()) => {
                        // the web's snackbar
                        crate::ui::kit::snackbar::notify(
                            t("Password changed successfully.").into_owned(),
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
}

impl Render for EditPassword {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::ui::stream_privacy::private(crate::ui::stream_privacy::Private::Details, window);
        let weak = cx.entity().downgrade();
        let mismatch = self
            .mismatch(cx)
            .then(|| t("Passwords don't match.").into_owned());
        Frame::new("edit-password")
            .title(t("Change your password").into_owned())
            .error(self.error.clone())
            .action(Action::cancel())
            .action(
                Action::new(t("Change password").into_owned())
                    .disabled(!self.can_submit(cx))
                    .loading(self.loading)
                    .on_click(move |window, cx| {
                        weak.update(cx, |v, cx| v.submit(window, cx)).ok();
                    }),
            )
            .child(
                column_lg()
                    .child(
                        kit::field("pw-current", &self.current)
                            .label(t("Current password").into_owned())
                            .password()
                            .render(window, cx),
                    )
                    .child(
                        kit::field("pw-new", &self.password)
                            .label(t("New password").into_owned())
                            .password()
                            .render(window, cx),
                    )
                    .child(with_error(
                        kit::field("pw-confirm", &self.confirm)
                            .label(t("Confirm new password").into_owned())
                            .password()
                            .invalid(mismatch.is_some())
                            .render(window, cx),
                        mismatch,
                        cx,
                    )),
            )
    }
}

// -------------------------------------------------------------- MFAFlow

/// What [`open_mfa_flow`] hands back: the ticket token, or None when the
/// person cancelled or closed the dialog.
pub type TicketCallback = Box<dyn FnOnce(Option<String>, &mut Window, &mut App)>;

/// `MFAFlowModal` for the signed-in account: asks for the password, an
/// authenticator code or a recovery code, creates an MFA ticket
/// (`PUT /auth/mfa/ticket`) and calls `callback` with its token (never log
/// it). Every way out without a ticket (Cancel, Escape, X, the backdrop)
/// calls it with None, so the action that asked never waits forever. The
/// dialog closes before `callback` runs, so it may open the next one.
///
/// ```ignore
/// account::open_mfa_flow(window, cx, &state, move |ticket, window, cx| {
///     let Some(ticket) = ticket else { return };
///     // api.delete_server(&id, &ticket) …
/// });
/// ```
pub fn open_mfa_flow(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    callback: impl FnOnce(Option<String>, &mut Window, &mut App) + 'static,
) -> Entity<MfaFlow> {
    let callback: Rc<RefCell<Option<TicketCallback>>> =
        Rc::new(RefCell::new(Some(Box::new(callback))));
    let view = cx.new(|cx| MfaFlow::new(state.clone(), callback, window, cx));
    frame::open(window, cx, Size::Md, false, view.clone());
    dev_weak(cx, &view, MfaFlow::dev);
    view
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Method {
    Password,
    Totp,
    Recovery,
}

pub struct MfaFlow {
    state: Entity<AppState>,
    callback: Rc<RefCell<Option<TicketCallback>>>,
    methods: Option<Vec<Method>>,
    selected: Option<Method>,
    password: Entity<InputState>,
    totp: Entity<InputState>,
    recovery: Entity<InputState>,
    busy: bool,
    error: Option<String>,
    _subs: Vec<Subscription>,
}

impl MfaFlow {
    fn new(
        state: Entity<AppState>,
        callback: Rc<RefCell<Option<TicketCallback>>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let password = input(window, cx, "", None, true);
        let totp = input(window, cx, "", Some("000000".into()), false);
        let recovery = input(window, cx, "", None, false);
        let subs = vec![
            watch(window, cx, &password, Self::submit),
            watch(window, cx, &totp, Self::submit),
            watch(window, cx, &recovery, Self::submit),
        ];
        // every dismissal cancels the flow
        when_released(window, cx, callback.clone(), None);
        // `mfa.availableMethods`: the authenticator (and recovery codes)
        // when one is on, else the password
        super::call(
            &state,
            window,
            cx,
            |api| async move { api.mfa_status().await },
            |this: &mut Self, r, window, cx| {
                match r {
                    Ok(s) => {
                        let list = if s.totp_mfa {
                            if s.recovery_active {
                                vec![Method::Totp, Method::Recovery]
                            } else {
                                vec![Method::Totp]
                            }
                        } else {
                            vec![Method::Password]
                        };
                        // the first one that is not a recovery code is chosen
                        this.selected = list.iter().copied().find(|m| *m != Method::Recovery);
                        this.methods = Some(list);
                        this.focus_field(window, cx);
                    }
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
        Self {
            state,
            callback,
            methods: None,
            selected: None,
            password,
            totp,
            recovery,
            busy: false,
            error: None,
            _subs: subs,
        }
    }

    fn dev(&mut self, cmd: &str, a: &str, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            "type" => {
                if let Some(f) = self.field() {
                    set_value(&f, a, window, cx)
                }
            }
            "pick" => {
                let i: usize = a.parse().unwrap_or(0);
                if let Some(m) = self.methods.as_ref().and_then(|l| l.get(i)).copied() {
                    self.select(m, window, cx);
                }
            }
            // the choice list, as with more than one method
            "list" => {
                self.methods = Some(vec![Method::Totp, Method::Recovery]);
                self.selected = None;
            }
            "back" => self.back(window, cx),
            "ok" => self.submit(window, cx),
            _ => {}
        }
        cx.notify();
    }

    fn field(&self) -> Option<Entity<InputState>> {
        self.selected.map(|m| match m {
            Method::Password => self.password.clone(),
            Method::Totp => self.totp.clone(),
            Method::Recovery => self.recovery.clone(),
        })
    }

    fn focus_field(&self, window: &mut Window, cx: &mut App) {
        if let Some(f) = self.field() {
            f.update(cx, |s, cx| s.focus(window, cx));
        }
    }

    fn clear(&self, window: &mut Window, cx: &mut App) {
        for f in [&self.password, &self.totp, &self.recovery] {
            set_value(f, "", window, cx);
        }
    }

    fn select(&mut self, m: Method, window: &mut Window, cx: &mut Context<Self>) {
        self.selected = Some(m);
        // form values clear when switching methods
        self.clear(window, cx);
        self.focus_field(window, cx);
        cx.notify();
    }

    fn cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let cb = self.callback.borrow_mut().take();
        window.close_dialog(cx);
        if let Some(cb) = cb {
            cb(None, window, cx);
        }
    }

    fn back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.methods.as_ref().is_some_and(|l| l.len() == 1) {
            self.cancel(window, cx);
        } else {
            self.selected = None;
            self.clear(window, cx);
            cx.notify();
        }
    }

    fn can_submit(&self, cx: &App) -> bool {
        [&self.password, &self.totp, &self.recovery]
            .iter()
            .any(|f| !value(f, cx).is_empty())
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy || !self.can_submit(cx) {
            return;
        }
        let Some(method) = self.selected else { return };
        let response = match method {
            Method::Password => v0::MFAResponse::Password {
                password: value(&self.password, cx),
            },
            Method::Totp => v0::MFAResponse::Totp {
                totp_code: compact(&value(&self.totp, cx)),
            },
            Method::Recovery => v0::MFAResponse::Recovery {
                recovery_code: compact(&value(&self.recovery, cx)),
            },
        };
        self.busy = true;
        self.error = None;
        cx.notify();
        super::call(
            &self.state,
            window,
            cx,
            move |api| async move {
                match api.mfa_ticket(&response).await {
                    // a wrong or already used code
                    Err(e)
                        if method != Method::Password
                            && e.kind().as_deref() == Some("InvalidToken") =>
                    {
                        Ok(None)
                    }
                    r => r.map(Some),
                }
            },
            move |this: &mut Self, r, window, cx| {
                this.busy = false;
                match r {
                    Ok(None) => {
                        this.error = Some(
                            match method {
                                Method::Recovery => t("This recovery code didn't work. Check it and try again."),
                                _ => t("This code didn't work. Wait for the next code and enter it once."),
                            }
                            .into_owned(),
                        );
                    }
                    Ok(Some(ticket)) => {
                        // close first: what the ticket is for may open the next dialog
                        let cb = this.callback.borrow_mut().take();
                        window.close_dialog(cx);
                        if let Some(cb) = cb {
                            cb(Some(ticket.token), window, cx);
                        }
                    }
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }
}

/// `CategoryButton action="chevron"`: a 48px card row with a 20px icon.
fn category_button(
    id: &'static str,
    icon: L,
    label: String,
    on_click: impl Fn(&mut Window, &mut App) + 'static,
    cx: &App,
) -> impl IntoElement {
    let p = colors(cx);
    let chevron = if crate::ui::is_rtl() {
        L::ChevronLeft
    } else {
        L::ChevronRight
    };
    let hover = p.selected;
    parts::hrow()
        .id(id)
        .w_full()
        .min_w_0()
        .min_h(px(48.))
        .px(px(14.))
        .py(px(11.))
        .gap(px(12.))
        .items_center()
        .rounded(px(14.))
        .border_1()
        .border_color(parts::card_border())
        .bg(p.card)
        .shadow(parts::card_lift())
        .cursor_pointer()
        .hover(move |d| d.bg(hover))
        .on_click(move |_, window, cx| on_click(window, cx))
        .child(
            Icon::new(icon)
                .size(px(20.))
                .text_color(parts::icon_neutral(&p)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(14.))
                .line_height(px(20.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(p.fg_primary)
                .truncate()
                .child(label),
        )
        .child(
            Icon::new(chevron)
                .size(px(20.))
                .text_color(parts::icon_neutral(&p)),
        )
}

impl Render for MfaFlow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::ui::stream_privacy::private(crate::ui::stream_privacy::Private::Details, window);
        let weak = cx.entity().downgrade();
        let mut f = Frame::new("mfa-flow")
            .title(t("Confirm it's you").into_owned())
            .error(self.error.clone());
        f = match self.selected {
            Some(_) => {
                let single = self.methods.as_ref().is_some_and(|l| l.len() == 1);
                let (w1, w2) = (weak.clone(), weak.clone());
                f.action(
                    Action::new(if single { t("Cancel") } else { t("Back") }.into_owned())
                        .on_click(move |window, cx| {
                            w1.update(cx, |v, cx| v.back(window, cx)).ok();
                        }),
                )
                .action(
                    Action::new(t("Confirm").into_owned())
                        .disabled(!self.can_submit(cx))
                        .loading(self.busy)
                        .on_click(move |window, cx| {
                            w2.update(cx, |v, cx| v.submit(window, cx)).ok();
                        }),
                )
            }
            None => f.action(Action::cancel().on_click(move |window, cx| {
                weak.update(cx, |v, cx| v.cancel(window, cx)).ok();
            })),
        };
        let mut body = frame::column();
        if self.selected.is_none() {
            body = body.child(frame::text(t("How do you want to confirm?").into_owned()));
        }
        body = match (self.selected, self.methods.clone()) {
            (Some(m), _) => {
                let field = match m {
                    Method::Password => kit::field("mfa-password", &self.password)
                        .label(t("Password").into_owned())
                        .password(),
                    Method::Totp => kit::field("mfa-totp", &self.totp)
                        .label(t("Code from your authenticator app").into_owned()),
                    Method::Recovery => kit::field("mfa-recovery", &self.recovery)
                        .label(t("Recovery code").into_owned()),
                };
                body.child(field.render(window, cx))
            }
            (None, Some(list)) => {
                for (i, m) in list.into_iter().enumerate() {
                    let (icon, label) = match m {
                        Method::Password => (L::RectangleEllipsis, t("Password")),
                        Method::Totp => (L::Smartphone, t("Authenticator app")),
                        Method::Recovery => (L::Key, t("Recovery code")),
                    };
                    let w = weak_entity(cx);
                    let id: &'static str =
                        ["mfa-method-0", "mfa-method-1", "mfa-method-2"][i.min(2)];
                    body = body.child(category_button(
                        id,
                        icon,
                        label.into_owned(),
                        move |window, cx| {
                            w.update(cx, |v, cx| v.select(m, window, cx)).ok();
                        },
                        cx,
                    ));
                }
                body
            }
            // CircularProgress
            (None, None) => body.child(
                div()
                    .w_full()
                    .flex()
                    .justify_center()
                    .child(frame::spinner(colors(cx).accent, "mfa-loading")),
            ),
        };
        f.child(body)
    }
}

fn weak_entity<V: 'static>(cx: &Context<V>) -> gpui::WeakEntity<V> {
    cx.entity().downgrade()
}

// -------------------------------------------------------- MFAEnableTOTP

type DoneCallback = Box<dyn FnOnce(bool, &mut Window, &mut App)>;

/// `MFAEnableTOTPModal`: the QR code and secret for an authenticator app,
/// then the first code (`PUT /auth/mfa/totp`). `on_done(true)` once the
/// authenticator is on; `on_done(false)` when closed or cancelled.
pub fn open_mfa_enable_totp(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    identifier: String,
    secret: String,
    on_done: impl FnOnce(bool, &mut Window, &mut App) + 'static,
) -> Entity<MfaEnableTotp> {
    let view = cx.new(|cx| {
        MfaEnableTotp::new(
            state.clone(),
            identifier,
            secret,
            Box::new(on_done),
            window,
            cx,
        )
    });
    frame::open(window, cx, Size::Md, false, view.clone());
    view.read(cx)
        .code
        .clone()
        .update(cx, |s, cx| s.focus(window, cx));
    dev_weak(cx, &view, MfaEnableTotp::dev);
    view
}

pub struct MfaEnableTotp {
    state: Entity<AppState>,
    secret: String,
    /// `otpauth://totp/Zrzur:<identifier>?secret=<secret>&issuer=Zrzur`
    qr: Option<Rc<Vec<Vec<bool>>>>,
    code: Entity<InputState>,
    pending: bool,
    error: Option<String>,
    done: Rc<RefCell<Option<DoneCallback>>>,
    _subs: Vec<Subscription>,
}

impl MfaEnableTotp {
    fn new(
        state: Entity<AppState>,
        identifier: String,
        secret: String,
        done: DoneCallback,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let uri = format!("otpauth://totp/Zrzur:{identifier}?secret={secret}&issuer=Zrzur");
        let code = input(window, cx, "", None, false);
        let subs = vec![watch(window, cx, &code, Self::submit)];
        let done = Rc::new(RefCell::new(Some(done)));
        when_released(window, cx, done.clone(), false);
        Self {
            state,
            secret,
            qr: qr::encode(&uri).map(Rc::new),
            code,
            pending: false,
            error: None,
            done,
            _subs: subs,
        }
    }

    fn dev(&mut self, cmd: &str, a: &str, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            "type" => set_value(&self.code, a, window, cx),
            "ok" => self.submit(window, cx),
            _ => {}
        }
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let code = compact(&value(&self.code, cx));
        if self.pending || code.is_empty() {
            return;
        }
        self.pending = true;
        self.error = None;
        cx.notify();
        super::call(
            &self.state,
            window,
            cx,
            move |api| async move { api.totp_enable(&code).await },
            |this: &mut Self, r, window, cx| {
                this.pending = false;
                match r {
                    Ok(()) => {
                        let cb = this.done.borrow_mut().take();
                        window.close_dialog(cx);
                        if let Some(cb) = cb {
                            cb(true, window, cx);
                        }
                    }
                    // the web's `showError`
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }
}

/// The QR code: 156 square, white, radius 4, 8 padding, the code 140 wide
/// in black (`QRCodeSVG`, no margin).
fn qr_box(modules: Option<Rc<Vec<Vec<bool>>>>) -> impl IntoElement {
    div()
        .flex_none()
        .size(px(156.))
        .p(px(8.))
        .rounded(px(4.))
        .bg(gpui::white())
        .flex()
        .items_center()
        .justify_center()
        .child(
            canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    let Some(m) = &modules else { return };
                    let cell = f32::from(bounds.size.width) / m.len() as f32;
                    for (y, row) in m.iter().enumerate() {
                        for (x, &dark) in row.iter().enumerate() {
                            if dark {
                                let origin = bounds.origin
                                    + gpui::point(px(x as f32 * cell), px(y as f32 * cell));
                                window.paint_quad(gpui::fill(
                                    gpui::Bounds::new(origin, gpui::size(px(cell), px(cell))),
                                    gpui::black(),
                                ));
                            }
                        }
                    }
                },
            )
            .size(px(140.)),
        )
}

impl Render for MfaEnableTotp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::ui::stream_privacy::private(crate::ui::stream_privacy::Private::Details, window);
        let weak = cx.entity().downgrade();
        let can = !value(&self.code, cx).trim().is_empty();
        Frame::new("mfa-enable-totp")
            .title(t("Enable authenticator app").into_owned())
            .description(
                t("Please scan or use the token below in your authenticator app.").into_owned(),
            )
            .error(self.error.clone())
            .action(Action::cancel())
            .action(
                Action::new(t("Continue").into_owned())
                    .disabled(!can)
                    .on_click(move |window, cx| {
                        weak.update(cx, |v, cx| v.submit(window, cx)).ok();
                    }),
            )
            .disabled(self.pending)
            .child(
                frame::column()
                    .child(
                        frame::column_align().child(qr_box(self.qr.clone())).child(
                            div()
                                .font_family(crate::ui::reading::code_font())
                                .child(self.secret.clone()),
                        ),
                    )
                    .child(
                        kit::field("mfa-totp-code", &self.code)
                            .label(t("Enter code").into_owned())
                            .render(window, cx),
                    ),
            )
    }
}

// ---------------------------------------------------------- MFARecovery

/// `MFARecoveryModal`: the recovery codes, shown once, with Reset (a new
/// set after an MFA ticket).
pub fn open_mfa_recovery(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    codes: Vec<String>,
) -> Entity<MfaRecovery> {
    let view = cx.new(|_| MfaRecovery {
        state: state.clone(),
        codes,
        error: None,
    });
    frame::open(window, cx, Size::Sm, false, view.clone());
    super::dev_view(cx, &view, MfaRecovery::dev);
    view
}

pub struct MfaRecovery {
    state: Entity<AppState>,
    codes: Vec<String>,
    error: Option<String>,
}

impl MfaRecovery {
    fn dev(&mut self, cmd: &str, _: &str, window: &mut Window, cx: &mut Context<Self>) {
        if cmd == "reset" {
            self.reset(window, cx);
        }
    }

    fn reset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let weak = cx.entity().downgrade();
        let state = self.state.clone();
        open_mfa_flow(window, cx, &state, move |ticket, window, cx| {
            let Some(ticket) = ticket else { return };
            weak.update(cx, |v, cx| {
                let state = v.state.clone();
                super::call(
                    &state,
                    window,
                    cx,
                    move |api| async move { api.generate_recovery_codes(&ticket).await },
                    |this: &mut Self, r, _, cx| {
                        match r {
                            Ok(codes) => {
                                this.codes = codes;
                                this.error = None;
                            }
                            // the web's `showError`
                            Err(e) => this.error = Some(e),
                        }
                        cx.notify();
                    },
                );
            })
            .ok();
        });
    }
}

impl Render for MfaRecovery {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::ui::stream_privacy::private(crate::ui::stream_privacy::Private::Details, window);
        let weak = cx.entity().downgrade();
        // `List`: two columns, centred, in the monospace font
        let rows: Vec<AnyElement> = self
            .codes
            .chunks(2)
            .map(|pair| {
                crate::ui::kit::hrow()
                    .w_full()
                    .children(
                        pair.iter()
                            .map(|c| div().flex_1().flex().justify_center().child(c.clone())),
                    )
                    .into_any_element()
            })
            .collect();
        Frame::new("mfa-recovery")
            .title(t("Your recovery codes").into_owned())
            .description(t("Please save these to a safe location.").into_owned())
            .error(self.error.clone())
            .action(
                Action::new(t("Reset").into_owned())
                    .variant(ActionVariant::Destructive)
                    .on_click(move |window, cx| {
                        weak.update(cx, |v, cx| v.reset(window, cx)).ok();
                    }),
            )
            .action(Action::new(t("Done").into_owned()))
            .child(
                v_flex()
                    .w_full()
                    .font_family(crate::ui::reading::code_font())
                    .children(rows),
            )
    }
}

// ----------------------------------------------------------- E2eeUnlock

/// `E2eeUnlockModal` (proposal 0023): a passkey or the 12 recovery words.
/// (lane e2ee) The words unlock through `crate::e2ee`; passkeys follow when
/// the desktop can ask a passkey for its PRF (until then no passkey button,
/// as the web without `passkeysAvailable()`).
pub fn open_e2ee_unlock(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
) -> Entity<E2eeUnlock> {
    let view = cx.new(|cx| E2eeUnlock::new(state.clone(), window, cx));
    frame::open(window, cx, Size::Md, false, view.clone());
    view.read(cx)
        .words
        .clone()
        .update(cx, |s, cx| s.focus(window, cx));
    super::dev_view(cx, &view, E2eeUnlock::dev);
    view
}

pub struct E2eeUnlock {
    _state: Entity<AppState>,
    words: Entity<InputState>,
    /// (lane e2ee) unlocked: the dialog closes at its next frame
    done: bool,
    busy: bool,
    error: Option<String>,
    _subs: Vec<Subscription>,
}

impl E2eeUnlock {
    fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let words = input(window, cx, "", None, false);
        let subs = vec![watch(window, cx, &words, Self::unlock_words)];
        Self {
            _state: state,
            words,
            done: false,
            busy: false,
            error: None,
            _subs: subs,
        }
    }

    fn dev(&mut self, cmd: &str, a: &str, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            "type" => set_value(&self.words, a, window, cx),
            "ok" => self.unlock_words(window, cx),
            _ => {}
        }
    }

    fn count(&self, cx: &App) -> usize {
        value(&self.words, cx).split_whitespace().count()
    }

    fn unlock_words(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if self.busy || self.count(cx) != 12 {
            return;
        }
        // (lane e2ee) the words go to the keys and are not kept
        self.busy = true;
        self.error = None;
        cx.notify();
        let words = value(&self.words, cx);
        crate::e2ee::unlock_with_words(words, cx, |this: &mut Self, result, cx| {
            this.busy = false;
            if result == Ok(true) {
                this.done = true;
            } else {
                this.error = Some(
                    t("These words do not unlock encryption. Check each word and try again.")
                        .into_owned(),
                );
            }
            cx.notify();
        });
    }
}

impl Render for E2eeUnlock {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::ui::stream_privacy::private(crate::ui::stream_privacy::Private::Details, window);
        // (lane e2ee) unlocked: the words leave the field, the dialog closes
        if std::mem::take(&mut self.done) {
            set_value(&self.words, "", window, cx);
            cx.defer_in(window, |_, window, cx| frame::close(window, cx));
        }
        let p = colors(cx);
        let weak = cx.entity().downgrade();
        let focused = self.words.read(cx).focus_handle(cx).is_focused(window);
        Frame::new("e2ee-unlock")
            .title(t("Unlock encryption").into_owned())
            .action(Action::cancel())
            .action(
                Action::new(t("Unlock with words").into_owned())
                    .disabled(self.busy || self.count(cx) != 12)
                    .on_click(move |window, cx| {
                        weak.update(cx, |v, cx| v.unlock_words(window, cx)).ok();
                    }),
            )
            .disabled(self.busy)
            .child(
                column_lg()
                    // Text body medium: 15 / 22.4
                    .child(div().text_size(px(15.)).line_height(px(22.4)).child(
                        crate::ui::dir_text::says(t(
                            "Your encrypted chats open only on devices you unlock. The keys stay in this app's memory until you lock, sign out or close it.",
                        )),
                    ))
                    // the passkey button shows only where passkeys work
                    // (`passkeysAvailable()`); this app has none yet
                    .child(
                        v_flex()
                            .w_full()
                            // Text label medium: 12 / 16, 500
                            .child(
                                frame::field_label(&p, t("Or type your 12 recovery words").into_owned()),
                            )
                            // `Words`: 6 above, 10/12 padding, monospace 14,
                            // radius 10, 1px outline, the low surface, 3 rows
                            .child(
                                div()
                                    .mt(px(6.))
                                    .w_full()
                                    .min_h(px(78.))
                                    .px(px(12.))
                                    .py(px(10.))
                                    .rounded(px(crate::ui::kit::shape::field()))
                                    .border_1()
                                    .border_color(if focused { p.accent } else { parts::field_border() })
                                    .bg(p.field)
                                    .font_family(crate::ui::reading::code_font())
                                    .text_size(px(14.))
                                    .text_color(p.fg_primary)
                                    .child(Input::new(&self.words).appearance(false).w_full()),
                            ),
                    )
                    .when_some(self.error.clone(), |d, e| {
                        d.child(div().text_size(px(12.)).line_height(px(16.)).text_color(p.error).child(e))
                    }),
            )
    }
}

// -------------------------------------------------------- RenameSession

/// `RenameSessionModal`. `on_done` runs after the new name is saved (for
/// the session list to reload).
pub fn open_rename_session(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    id: String,
    name: String,
    on_done: impl Fn(&mut Window, &mut App) + 'static,
) -> Entity<RenameSession> {
    let view =
        cx.new(|cx| RenameSession::new(state.clone(), id, &name, Rc::new(on_done), window, cx));
    frame::open(window, cx, Size::Md, false, view.clone());
    view.read(cx)
        .name
        .clone()
        .update(cx, |s, cx| s.focus(window, cx));
    super::dev_view(cx, &view, RenameSession::dev);
    view
}

pub struct RenameSession {
    state: Entity<AppState>,
    id: String,
    name: Entity<InputState>,
    pending: bool,
    error: Option<String>,
    on_done: Rc<dyn Fn(&mut Window, &mut App)>,
    _subs: Vec<Subscription>,
}

impl RenameSession {
    fn new(
        state: Entity<AppState>,
        id: String,
        name: &str,
        on_done: Rc<dyn Fn(&mut Window, &mut App)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let name = input(
            window,
            cx,
            name,
            Some(t("Enter a new name for this session").into_owned()),
            false,
        );
        let subs = vec![watch(window, cx, &name, Self::submit)];
        Self {
            state,
            id,
            name,
            pending: false,
            error: None,
            on_done,
            _subs: subs,
        }
    }

    fn dev(&mut self, cmd: &str, a: &str, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            "type" => set_value(&self.name, a, window, cx),
            "ok" => self.submit(window, cx),
            _ => {}
        }
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = value(&self.name, cx);
        if self.pending || name.is_empty() {
            return;
        }
        self.pending = true;
        self.error = None;
        cx.notify();
        let id = self.id.clone();
        super::call(
            &self.state,
            window,
            cx,
            move |api| async move { api.rename_session(&id, &name).await },
            |this: &mut Self, r, window, cx| {
                this.pending = false;
                match r {
                    Ok(_) => {
                        window.close_dialog(cx);
                        (this.on_done)(window, cx);
                    }
                    // the web's `showError`
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }
}

impl Render for RenameSession {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::ui::stream_privacy::private(crate::ui::stream_privacy::Private::Details, window);
        let weak = cx.entity().downgrade();
        let can = !value(&self.name, cx).is_empty();
        Frame::new("rename-session")
            .title(t("Rename session").into_owned())
            .error(self.error.clone())
            .action(Action::cancel())
            .action(
                Action::new(t("Rename").into_owned())
                    .disabled(!can)
                    .on_click(move |window, cx| {
                        weak.update(cx, |v, cx| v.submit(window, cx)).ok();
                    }),
            )
            .disabled(self.pending)
            .child(
                frame::column().child(
                    kit::field("session-name", &self.name)
                        .label(t("Name").into_owned())
                        .render(window, cx),
                ),
            )
    }
}

// ------------------------------------------------------ SignOutSessions

/// The session a [`open_sign_out_sessions`] dialog is about.
#[derive(Clone, Debug)]
pub struct SessionTarget {
    pub id: String,
    pub name: String,
    /// this device
    pub current: bool,
}

/// `SignOutSessionsModal`: log out of one session (`Some`), or of all the
/// others (`None`). This device needs no MFA ticket; the others do (the
/// MFA flow opens over this dialog). A failure stays in the dialog.
/// `on_done` runs after the sessions went.
pub fn open_sign_out_sessions(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    session: Option<SessionTarget>,
    on_done: impl Fn(&mut Window, &mut App) + 'static,
) -> Entity<SignOutSessions> {
    let view = cx.new(|_| SignOutSessions {
        state: state.clone(),
        session,
        pending: false,
        error: None,
        on_done: Rc::new(on_done),
    });
    frame::open(window, cx, Size::Sm, false, view.clone());
    super::dev_view(cx, &view, SignOutSessions::dev);
    view
}

pub struct SignOutSessions {
    state: Entity<AppState>,
    session: Option<SessionTarget>,
    pending: bool,
    error: Option<String>,
    on_done: Rc<dyn Fn(&mut Window, &mut App)>,
}

impl SignOutSessions {
    fn dev(&mut self, cmd: &str, _: &str, window: &mut Window, cx: &mut Context<Self>) {
        if cmd == "ok" {
            self.log_out(window, cx);
        }
    }

    fn done(&mut self, r: Result<(), String>, window: &mut Window, cx: &mut Context<Self>) {
        self.pending = false;
        match r {
            Ok(()) => {
                window.close_dialog(cx);
                (self.on_done)(window, cx);
            }
            Err(e) => self.error = Some(e),
        }
        cx.notify();
    }

    fn log_out(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.pending {
            return;
        }
        self.pending = true;
        self.error = None;
        cx.notify();
        if self.session.as_ref().is_some_and(|s| s.current) {
            // this device: ask the server first, since the normal way out
            // ignores a failure and leaves the session open
            super::call(
                &self.state,
                window,
                cx,
                |api| async move {
                    match api.logout().await {
                        Err(e) if !kind_is(&e, "InvalidSession") => Err(e),
                        _ => Ok(()),
                    }
                },
                |this: &mut Self, r, window, cx| {
                    let ok = r.is_ok();
                    this.done(r, window, cx);
                    if ok {
                        this.state.update(cx, |s, cx| {
                            s.close_settings(cx);
                            s.sign_out(cx);
                        });
                    }
                },
            );
            return;
        }
        let weak = cx.entity().downgrade();
        let state = self.state.clone();
        open_mfa_flow(window, cx, &state, move |ticket, window, cx| {
            weak.update(cx, |v, cx| {
                // closing or cancelling the confirmation keeps every session
                let Some(ticket) = ticket else {
                    v.pending = false;
                    window.close_dialog(cx);
                    cx.notify();
                    return;
                };
                let id = v.session.as_ref().map(|s| s.id.clone());
                let state = v.state.clone();
                super::call(
                    &state,
                    window,
                    cx,
                    move |api| async move {
                        match id {
                            None => api.revoke_all_sessions_with_ticket(&ticket, false).await,
                            Some(id) => match api.revoke_session_with_ticket(&id, &ticket).await {
                                Err(e) if !kind_is(&e, "UnknownUser") => Err(e),
                                _ => Ok(()),
                            },
                        }
                    },
                    |this: &mut Self, r, window, cx| this.done(r, window, cx),
                );
            })
            .ok();
        });
    }
}

impl Render for SignOutSessions {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::ui::stream_privacy::private(crate::ui::stream_privacy::Private::Details, window);
        let p = colors(cx);
        let weak = cx.entity().downgrade();
        let (title, body) = match &self.session {
            Some(s) if s.current => (
                t("Log out of this device?").into_owned(),
                t("You will need to sign in again."),
            ),
            Some(s) => (
                super::plain(&zrzur_i18n::t_args(
                    "Log out of <0>{name}</0>?",
                    &[("name", arg(s.name.clone()))],
                )),
                t("That device will need to sign in again."),
            ),
            None => (
                t("Log out of all other sessions?").into_owned(),
                t("This device stays signed in."),
            ),
        };
        Frame::new("sign-out-sessions")
            .danger()
            .title(title)
            .description(body.into_owned())
            .action(Action::cancel())
            .action(
                Action::new(t("Log out").into_owned())
                    .icon(L::LogOut)
                    .variant(ActionVariant::Destructive)
                    .loading(self.pending)
                    .on_click(move |window, cx| {
                        weak.update(cx, |v, cx| v.log_out(window, cx)).ok();
                    }),
            )
            .disabled(self.pending)
            .child(frame::column().when_some(self.error.clone(), |d, e| {
                // `Failure`: 12/16 padding, the box colours, 13px
                d.child(
                    div()
                        .px(px(16.))
                        .py(px(12.))
                        .rounded(px(frame::BOX_RADIUS))
                        .bg(frame::box_bg())
                        .border_1()
                        .border_color(frame::box_border())
                        .text_color(p.fg_primary)
                        .text_size(px(13.))
                        .child(e),
                )
            }))
    }
}

// ------------------------------------------------------- SwitchAccounts

/// `MAX_ACCOUNTS`: accounts one device can be signed in to.
pub const MAX_ACCOUNTS: usize = 5;

/// `SwitchAccountsModal`: the accounts signed in on this device; open
/// another, add one, or log out of one.
pub fn open_switch_accounts(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
) -> Entity<SwitchAccounts> {
    let view = cx.new(|_| SwitchAccounts {
        state: state.clone(),
        busy: None,
    });
    frame::open(window, cx, Size::Sm, false, view.clone());
    super::dev_view(cx, &view, SwitchAccounts::dev);
    view
}

pub struct SwitchAccounts {
    state: Entity<AppState>,
    /// the account being opened or logged out of
    busy: Option<String>,
}

impl SwitchAccounts {
    fn dev(&mut self, cmd: &str, a: &str, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            "open" => self.open(a.to_owned(), window, cx),
            "logout" => self.log_out(a.to_owned(), window, cx),
            "add" => self.add(window, cx),
            _ => {}
        }
    }

    /// The open account.
    fn active(&self, cx: &App) -> Option<String> {
        // (secfix) by `Account::key` (server and user)
        let s = self.state.read(cx);
        s.open_account_key().or_else(|| s.accounts.current.clone())
    }

    fn open(&mut self, user: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy.is_some() || Some(&user) == self.active(cx).as_ref() {
            return;
        }
        self.busy = Some(user.clone());
        window.close_dialog(cx);
        self.state.update(cx, |s, cx| s.switch_account(&user, cx));
    }

    fn log_out(&mut self, user: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy.is_some() {
            return;
        }
        if Some(&user) == self.active(cx).as_ref() {
            window.close_dialog(cx);
            self.state.update(cx, |s, cx| s.sign_out(cx));
        } else {
            self.state.update(cx, |s, cx| s.log_out_saved(&user, cx));
        }
        cx.notify();
    }

    fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy.is_some() {
            return;
        }
        self.busy = Some("add".into());
        window.close_dialog(cx);
        self.state.update(cx, |s, cx| s.add_account(cx));
    }
}

impl Render for SwitchAccounts {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::ui::stream_privacy::private(crate::ui::stream_privacy::Private::Details, window);
        let p = colors(cx);
        let weak = cx.entity().downgrade();
        let busy = self.busy.is_some();
        let (accounts, active) = {
            let s = self.state.read(cx);
            let me = s.store.me().map(|u| u.id.clone());
            // (secfix) each account by `Account::key` (server and user)
            let open_key = s.open_account_key();
            // the open account first when it was not saved (a development token)
            // (lane accounts) the open one first (`getAccounts`), each as the
            // list last saw it: name, username and avatar (`SavedAccount`)
            let mut ids: Vec<(
                String,
                String,
                String,
                String,
                Option<String>,
                Option<String>,
            )> = s
                .accounts
                .ordered()
                .into_iter()
                .map(|a| {
                    let (key, host) = (a.key().to_owned(), a.elsewhere());
                    (key, a.user_id, a.name, a.username, a.avatar, host)
                })
                .collect();
            if let (Some(me), Some(key)) = (&me, &open_key)
                && !ids.iter().any(|(k, ..)| k == key)
            {
                ids.insert(
                    0,
                    (
                        key.clone(),
                        me.clone(),
                        String::new(),
                        String::new(),
                        None,
                        None,
                    ),
                );
            }
            let list: Vec<(String, String, Option<String>, Option<String>)> = ids
                .into_iter()
                .map(|(key, id, saved, saved_username, saved_avatar, host)| {
                    // only the open account's own user is read from the store
                    let user = (open_key.as_deref() == Some(key.as_str()))
                        .then(|| s.store.user(&id))
                        .flatten();
                    let username = user
                        .map(|u| u.username.clone())
                        .or_else(|| Some(saved_username).filter(|n| !n.is_empty()));
                    let name = user
                        .map(|u| u.display_name.clone().unwrap_or_else(|| u.username.clone()))
                        .or_else(|| Some(saved).filter(|n| !n.is_empty()))
                        .or_else(|| username.clone());
                    let avatar = if user.is_some() {
                        crate::ui::avatar::user_avatar(s, &id, None)
                    } else {
                        saved_avatar
                    };
                    // an account on another server says where it is
                    let below = match (username, host) {
                        (Some(u), Some(h)) => Some(format!("{u} · {h}")),
                        (u, h) => u.or(h),
                    };
                    (key, name.unwrap_or_else(|| "…".into()), below, avatar)
                })
                .collect();
            (list, open_key.or_else(|| s.accounts.current.clone()))
        };
        let can_add = accounts.len() < MAX_ACCOUNTS;
        let accent_border = crate::ui::frame::mix(p.accent, parts::border_subtle(), 0.45);
        let mut list = v_flex().w_full().gap(px(8.));
        for (i, (id, name, username, avatar)) in accounts.into_iter().enumerate() {
            let is_active = active.as_deref() == Some(id.as_str());
            let (w1, w2) = (weak.clone(), weak.clone());
            let (id1, id2) = (id.clone(), id.clone());
            let hover = p.fg_primary.opacity(0.04);
            let danger = parts::danger(&p);
            let pick = parts::hrow()
                .id(("account-switch", i))
                .flex_1()
                .min_w_0()
                .items_center()
                .gap(px(12.))
                .min_h(px(52.))
                .px(px(10.))
                .py(px(8.))
                .rounded(px(frame::BOX_RADIUS))
                .text_color(p.fg_primary)
                .when(!is_active && !busy, |d| {
                    d.cursor_pointer()
                        .hover(move |d| d.bg(hover))
                        .on_click(move |_, window, cx| {
                            w1.update(cx, |v, cx| v.open(id1.clone(), window, cx)).ok();
                        })
                })
                .child(crate::ui::avatar::avatar(avatar, 36., &p, None))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap(px(2.))
                        .child(
                            div()
                                .text_size(px(15.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .truncate()
                                .child(name),
                        )
                        .when_some(username, |d, u| {
                            d.child(
                                div()
                                    .text_size(px(13.))
                                    .text_color(p.fg_muted)
                                    .truncate()
                                    .child(u),
                            )
                        }),
                );
            // the account in use shows by its accent border only (Maher 2026-12-15: no check mark)
            // IconButton toolbar xs: 32, radius 6; red on hover, colour only
            let logout = div()
                .id(("account-logout", i))
                .flex_none()
                .size(px(32.))
                .rounded(px(6.))
                .flex()
                .items_center()
                .justify_center()
                .text_color(parts::icon_muted())
                .when(busy, |d| d.opacity(0.5))
                .when(!busy, |d| {
                    d.cursor_pointer()
                        .hover(move |d| d.text_color(danger))
                        .on_click(move |_, window, cx| {
                            w2.update(cx, |v, cx| v.log_out(id2.clone(), window, cx))
                                .ok();
                        })
                })
                .tooltip(|window, cx| {
                    crate::ui::kit::tooltip::tooltip(t("Log out").into_owned())(window, cx)
                })
                .child(Icon::new(L::LogOut).size(px(18.)));
            list = list.child(
                parts::hrow()
                    .w_full()
                    .items_center()
                    .gap(px(4.))
                    .when(crate::ui::is_rtl(), |d| d.pl(px(8.)))
                    .when(!crate::ui::is_rtl(), |d| d.pr(px(8.)))
                    .rounded(px(frame::BOX_RADIUS))
                    .border_1()
                    .border_color(if is_active {
                        accent_border
                    } else {
                        frame::box_border()
                    })
                    .bg(frame::box_bg())
                    .child(pick)
                    .child(logout),
            );
        }
        if can_add {
            // the last row: a + in the avatar's place, the words in the name's
            let w3 = weak.clone();
            let add_hover_bg = p.fg_primary.opacity(0.05);
            let add_hover_fg = p.fg_primary;
            list = list.child(
                parts::hrow()
                    .id("account-add")
                    .w_full()
                    .items_center()
                    .gap(px(12.))
                    .min_h(px(54.))
                    .px(px(10.))
                    .py(px(8.))
                    .border_1()
                    .border_dashed()
                    .border_color(p.fg_primary.opacity(0.16))
                    .rounded(px(frame::BOX_RADIUS))
                    .text_color(p.fg_secondary)
                    .text_size(px(15.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .when(busy, |d| d.opacity(0.6))
                    .when(!busy, |d| {
                        d.cursor_pointer()
                            .hover(move |d| d.bg(add_hover_bg).text_color(add_hover_fg))
                            .on_click(move |_, window, cx| {
                                w3.update(cx, |v, cx| v.add(window, cx)).ok();
                            })
                    })
                    .child(
                        div()
                            .flex_none()
                            .size(px(36.))
                            .rounded(px(crate::ui::kit::shape::button())) // (lane buttons) no icon in a circle
                            .bg(p.fg_primary.opacity(0.06))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(Icon::new(L::Plus).size(px(18.))),
                    )
                    .child(t("Add an account").into_owned()),
            );
        }
        Frame::new("switch-accounts")
            .title(t("Switch accounts").into_owned())
            .description(
                t("Accounts signed in on this device. Only the open one gets notifications.")
                    .into_owned(),
            )
            .child(list)
            .when(!can_add, |f| {
                f.child(
                    div()
                        .mt(px(8.))
                        .mx(px(2.))
                        .text_size(px(13.))
                        .text_color(p.fg_muted)
                        .child(crate::ui::dir_text::says(zrzur_i18n::t_args(
                            "You can be signed in to up to {MAX_ACCOUNTS} accounts on one device.",
                            &[("MAX_ACCOUNTS", zrzur_i18n::Arg::Int(MAX_ACCOUNTS as i64))],
                        ))),
                )
            })
    }
}

// ------------------------------------------------------------ SignedOut

/// `SignedOutModal`: the session ended elsewhere.
pub fn open_signed_out(
    window: &mut Window,
    cx: &mut App,
    _state: &Entity<AppState>,
) -> Entity<SignedOut> {
    let view = cx.new(|_| SignedOut);
    frame::open(window, cx, Size::Md, false, view.clone());
    view
}

pub struct SignedOut;

impl Render for SignedOut {
    fn render(&mut self, window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        crate::ui::stream_privacy::private(crate::ui::stream_privacy::Private::Details, window);
        Frame::new("signed-out")
            .title(t("You've been signed out of Zrzur!").into_owned())
            .action(Action::new(t("OK").into_owned()))
    }
}

// ------------------------------------------------------------------ dev

/// Development command `modal <name> [args]` for the dialogs in this file;
//// false when the name is not one of them.
#[cfg(debug_assertions)]
pub fn dev_open(
    name: &str,
    args: &[&str],
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
) -> bool {
    match name {
        "add-friend" => {
            open_add_friend(window, cx, state);
        }
        "custom-status" => {
            open_custom_status(window, cx, state);
        }
        "edit-username" => {
            open_edit_username(window, cx, state);
        }
        "edit-email" => {
            open_edit_email(window, cx, state);
        }
        "edit-password" => {
            open_edit_password(window, cx, state);
        }
        "mfa-flow" => {
            open_mfa_flow(window, cx, state, |ticket, _, _| {
                // never the token itself
                log::warn!(
                    "dev mfa-flow: ticket {}",
                    if ticket.is_some() { "received" } else { "none" }
                );
            });
        }
        "mfa-totp" => {
            // a sample secret: the dialog is only looked at, never submitted
            let who = state
                .read(cx)
                .store
                .me()
                .map(|u| u.username.clone())
                .unwrap_or_default();
            open_mfa_enable_totp(
                window,
                cx,
                state,
                who,
                "JBSWY3DPEHPK3PXP".into(),
                |on, _, _| {
                    log::warn!("dev mfa-totp: {on}");
                },
            );
        }
        "mfa-recovery" => {
            // sample codes, to look at the layout
            let codes = (0..10u32)
                .map(|i| format!("{:04x}-{:04x}", 0x1a2b + i * 7, 0x9c8d - i * 5))
                .collect();
            open_mfa_recovery(window, cx, state, codes);
        }
        "e2ee-unlock" => {
            open_e2ee_unlock(window, cx, state);
        }
        "rename-session" => {
            let id = args.first().map(|s| s.to_string()).unwrap_or_default();
            let Some(api) = state.read(cx).api.clone() else {
                return true;
            };
            let state = state.clone();
            window
                .spawn(cx, async move |cx| {
                    let sessions = crate::runtime::run(async move { api.sessions().await }).await;
                    let name = match sessions {
                        Ok(Ok(list)) => list
                            .into_iter()
                            .find(|s| s.id == id)
                            .map(|s| s.name)
                            .unwrap_or_default(),
                        _ => String::new(),
                    };
                    let _ = cx.update(|window, cx| {
                        open_rename_session(window, cx, &state, id, name, |_, _| {});
                    });
                })
                .detach();
        }
        "sign-out-sessions" => {
            let current = state
                .read(cx)
                .accounts
                .current()
                .map(|c| c.session_id.clone());
            let session = args.first().map(|a| {
                let id = if *a == "current" {
                    current.clone().unwrap_or_default()
                } else {
                    a.to_string()
                };
                SessionTarget {
                    current: current.as_deref() == Some(id.as_str()),
                    name: id.clone(),
                    id,
                }
            });
            open_sign_out_sessions(window, cx, state, session, |_, _| {});
        }
        "switch-accounts" => {
            open_switch_accounts(window, cx, state);
        }
        "signed-out" => {
            open_signed_out(window, cx, state);
        }
        _ => return false,
    }
    true
}

// ------------------------------------------------------------------- QR

/// The QR code of `MFAEnableTOTP` (the web draws it with `solid-qr-code`).
mod qr {
    /// A QR code (ISO/IEC 18004) of `text` in byte mode at error correction
    /// level M, as `solid-qr-code` (Nayuki's `encodeText`) draws it with
    /// `level="medium"`: the smallest version that fits at M, the level raised
    /// while it still fits, the mask with the lowest penalty. Rows
    /// of dark (true) modules, no quiet zone. None when the text is too long.
    pub fn encode(text: &str) -> Option<Vec<Vec<bool>>> {
        // ECC_CODEWORDS_PER_BLOCK and NUM_ERROR_CORRECTION_BLOCKS per level
        // (L, M, Q, H), versions 1..=40 (index 0 unused)
        const ECC: [[u8; 41]; 4] = [
            [
                0, 7, 10, 15, 20, 26, 18, 20, 24, 30, 18, 20, 24, 26, 30, 22, 24, 28, 30, 28, 28,
                28, 28, 30, 30, 26, 28, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30,
            ],
            [
                0, 10, 16, 26, 18, 24, 16, 18, 22, 22, 26, 30, 22, 22, 24, 24, 28, 28, 26, 26, 26,
                26, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28,
            ],
            [
                0, 13, 22, 18, 26, 18, 24, 18, 22, 20, 24, 28, 26, 24, 20, 30, 24, 28, 28, 26, 30,
                28, 30, 30, 30, 30, 28, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30,
            ],
            [
                0, 17, 28, 22, 16, 22, 28, 26, 26, 24, 28, 24, 28, 22, 24, 24, 30, 28, 28, 26, 28,
                30, 24, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30,
            ],
        ];
        const BLOCKS: [[u8; 41]; 4] = [
            [
                0, 1, 1, 1, 1, 1, 2, 2, 2, 2, 4, 4, 4, 4, 4, 6, 6, 6, 6, 7, 8, 8, 9, 9, 10, 12, 12,
                12, 13, 14, 15, 16, 17, 18, 19, 19, 20, 21, 22, 24, 25,
            ],
            [
                0, 1, 1, 1, 2, 2, 4, 4, 4, 5, 5, 5, 8, 9, 9, 10, 10, 11, 13, 14, 16, 17, 17, 18,
                20, 21, 23, 25, 26, 28, 29, 31, 33, 35, 37, 38, 40, 43, 45, 47, 49,
            ],
            [
                0, 1, 1, 2, 2, 4, 4, 6, 6, 8, 8, 8, 10, 12, 16, 12, 17, 16, 18, 21, 20, 23, 23, 25,
                27, 29, 34, 34, 35, 38, 40, 43, 45, 48, 51, 53, 56, 59, 62, 65, 68,
            ],
            [
                0, 1, 1, 2, 4, 4, 4, 5, 6, 8, 8, 11, 11, 16, 16, 18, 16, 19, 21, 25, 25, 25, 34,
                30, 32, 35, 37, 40, 42, 45, 48, 51, 54, 57, 60, 63, 66, 70, 74, 77, 81,
            ],
        ];
        /// the format field's two bits per level
        const FORMAT: [u32; 4] = [1, 0, 3, 2];
        let bytes = text.as_bytes();
        let raw_modules = |v: usize| -> usize {
            let mut r = (16 * v + 128) * v + 64;
            if v >= 2 {
                let n = v / 7 + 2;
                r -= (25 * n - 10) * n - 55;
                if v >= 7 {
                    r -= 36;
                }
            }
            r
        };
        let data_codewords =
            |v: usize, e: usize| raw_modules(v) / 8 - ECC[e][v] as usize * BLOCKS[e][v] as usize;
        let used = |v: usize| 4 + if v <= 9 { 8 } else { 16 } + bytes.len() * 8;
        let version = (1..=40).find(|&v| used(v) <= data_codewords(v, 1) * 8)?;
        if bytes.len() >= 1 << 16 {
            return None;
        }
        // a higher level when it fits in the same version (`boostEcl`)
        let mut ecl = 1;
        for e in [2, 3] {
            if used(version) <= data_codewords(version, e) * 8 {
                ecl = e;
            }
        }
        let v = version;

        // data bits: mode, count, bytes, terminator, padding
        let mut bits: Vec<bool> = Vec::new();
        let push = |bits: &mut Vec<bool>, value: u32, len: usize| {
            for i in (0..len).rev() {
                bits.push((value >> i) & 1 == 1);
            }
        };
        push(&mut bits, 0b0100, 4);
        push(&mut bits, bytes.len() as u32, if v <= 9 { 8 } else { 16 });
        for &b in bytes {
            push(&mut bits, b as u32, 8);
        }
        let capacity = data_codewords(v, ecl) * 8;
        let term = (capacity - bits.len()).min(4);
        push(&mut bits, 0, term);
        let pad = (8 - bits.len() % 8) % 8;
        push(&mut bits, 0, pad);
        let mut fill = 0xEC;
        while bits.len() < capacity {
            push(&mut bits, fill, 8);
            fill ^= 0xEC ^ 0x11;
        }
        let data: Vec<u8> = bits
            .chunks(8)
            .map(|c| c.iter().fold(0u8, |a, &b| (a << 1) | b as u8))
            .collect();

        // error correction, interleaved
        let blocks = BLOCKS[ecl][v] as usize;
        let ecc_len = ECC[ecl][v] as usize;
        let raw = raw_modules(v) / 8;
        let short_blocks = blocks - raw % blocks;
        let short_len = raw / blocks;
        let divisor = rs_divisor(ecc_len);
        let mut parts: Vec<Vec<u8>> = Vec::new();
        let mut k = 0;
        for i in 0..blocks {
            let len = short_len - ecc_len + usize::from(i >= short_blocks);
            let dat = &data[k..k + len];
            k += len;
            let ecc = rs_remainder(dat, &divisor);
            let mut block = dat.to_vec();
            if i < short_blocks {
                block.push(0);
            }
            block.extend(ecc);
            parts.push(block);
        }
        let mut codewords = Vec::with_capacity(raw);
        for i in 0..parts[0].len() {
            for (j, block) in parts.iter().enumerate() {
                if i != short_len - ecc_len || j >= short_blocks {
                    codewords.push(block[i]);
                }
            }
        }

        let mut q = Grid::new(v, FORMAT[ecl]);
        q.function_patterns();
        q.codewords(&codewords);
        let mut best = (usize::MAX, 0u8);
        for mask in 0..8u8 {
            q.mask(mask);
            q.format_bits(mask);
            let p = q.penalty();
            if p < best.0 {
                best = (p, mask);
            }
            q.mask(mask);
        }
        q.mask(best.1);
        q.format_bits(best.1);
        Some(q.modules)
    }

    fn gf_mul(x: u8, y: u8) -> u8 {
        let mut z: u32 = 0;
        for i in (0..8).rev() {
            z = (z << 1) ^ ((z >> 7) * 0x11D);
            z ^= ((y as u32 >> i) & 1) * x as u32;
        }
        z as u8
    }

    fn rs_divisor(degree: usize) -> Vec<u8> {
        let mut result = vec![0u8; degree];
        result[degree - 1] = 1;
        let mut root = 1u8;
        for _ in 0..degree {
            for j in 0..degree {
                result[j] = gf_mul(result[j], root);
                if j + 1 < degree {
                    result[j] ^= result[j + 1];
                }
            }
            root = gf_mul(root, 0x02);
        }
        result
    }

    fn rs_remainder(data: &[u8], divisor: &[u8]) -> Vec<u8> {
        let mut result = vec![0u8; divisor.len()];
        for &b in data {
            let factor = b ^ result.remove(0);
            result.push(0);
            for (x, &y) in result.iter_mut().zip(divisor) {
                *x ^= gf_mul(y, factor);
            }
        }
        result
    }

    struct Grid {
        version: usize,
        size: usize,
        /// the level's two format bits
        level: u32,
        modules: Vec<Vec<bool>>,
        function: Vec<Vec<bool>>,
    }

    impl Grid {
        fn new(version: usize, level: u32) -> Self {
            let size = version * 4 + 17;
            Self {
                version,
                size,
                level,
                modules: vec![vec![false; size]; size],
                function: vec![vec![false; size]; size],
            }
        }

        fn set(&mut self, x: usize, y: usize, dark: bool) {
            self.modules[y][x] = dark;
            self.function[y][x] = true;
        }

        fn function_patterns(&mut self) {
            let size = self.size;
            for i in 0..size {
                self.set(6, i, i % 2 == 0);
                self.set(i, 6, i % 2 == 0);
            }
            let s = size as i32;
            for (cx, cy) in [(3, 3), (s - 4, 3), (3, s - 4)] {
                for dy in -4..=4i32 {
                    for dx in -4..=4i32 {
                        let dist = dx.abs().max(dy.abs());
                        let (x, y) = (cx + dx, cy + dy);
                        if (0..s).contains(&x) && (0..s).contains(&y) {
                            self.set(x as usize, y as usize, dist != 2 && dist != 4);
                        }
                    }
                }
            }
            let align = self.alignment_positions();
            let n = align.len();
            for i in 0..n {
                for j in 0..n {
                    if (i == 0 && j == 0) || (i == 0 && j == n - 1) || (i == n - 1 && j == 0) {
                        continue;
                    }
                    for dy in -2..=2i32 {
                        for dx in -2..=2i32 {
                            let x = (align[i] as i32 + dx) as usize;
                            let y = (align[j] as i32 + dy) as usize;
                            self.set(x, y, dx.abs().max(dy.abs()) != 1);
                        }
                    }
                }
            }
            self.format_bits(0);
            if self.version >= 7 {
                let mut rem = self.version as u32;
                for _ in 0..12 {
                    rem = (rem << 1) ^ ((rem >> 11) * 0x1F25);
                }
                let bits = (self.version as u32) << 12 | rem;
                for i in 0..18 {
                    let dark = (bits >> i) & 1 == 1;
                    let a = size - 11 + i % 3;
                    let b = i / 3;
                    self.set(a, b, dark);
                    self.set(b, a, dark);
                }
            }
        }

        fn alignment_positions(&self) -> Vec<usize> {
            if self.version == 1 {
                return vec![];
            }
            let n = self.version / 7 + 2;
            let step = (self.version * 8 + n * 3 + 5) / (n * 4 - 4) * 2;
            let mut r: Vec<usize> = (0..n - 1).map(|i| self.size - 7 - i * step).collect();
            r.push(6);
            r.reverse();
            r
        }

        fn format_bits(&mut self, mask: u8) {
            let data = self.level << 3 | mask as u32;
            let mut rem = data;
            for _ in 0..10 {
                rem = (rem << 1) ^ ((rem >> 9) * 0x537);
            }
            let bits = (data << 10 | rem) ^ 0x5412;
            let bit = |i: u32| (bits >> i) & 1 == 1;
            for i in 0..=5 {
                self.set(8, i as usize, bit(i));
            }
            self.set(8, 7, bit(6));
            self.set(8, 8, bit(7));
            self.set(7, 8, bit(8));
            for i in 9..15 {
                self.set(14 - i as usize, 8, bit(i));
            }
            let size = self.size;
            for i in 0..8 {
                self.set(size - 1 - i as usize, 8, bit(i));
            }
            for i in 8..15 {
                self.set(8, size - 15 + i as usize, bit(i));
            }
            self.set(8, size - 8, true);
        }

        fn codewords(&mut self, data: &[u8]) {
            let size = self.size;
            let mut i = 0usize;
            let mut right = size as i32 - 1;
            while right >= 1 {
                if right == 6 {
                    right = 5;
                }
                for vert in 0..size {
                    for j in 0..2 {
                        let x = (right - j) as usize;
                        let upward = ((right + 1) & 2) == 0;
                        let y = if upward { size - 1 - vert } else { vert };
                        if !self.function[y][x] && i < data.len() * 8 {
                            self.modules[y][x] = (data[i >> 3] >> (7 - (i & 7))) & 1 == 1;
                            i += 1;
                        }
                    }
                }
                right -= 2;
            }
        }

        fn mask(&mut self, mask: u8) {
            for y in 0..self.size {
                for x in 0..self.size {
                    let invert = match mask {
                        0 => (x + y) % 2 == 0,
                        1 => y % 2 == 0,
                        2 => x % 3 == 0,
                        3 => (x + y) % 3 == 0,
                        4 => (x / 3 + y / 2) % 2 == 0,
                        5 => x * y % 2 + x * y % 3 == 0,
                        6 => (x * y % 2 + x * y % 3) % 2 == 0,
                        _ => ((x + y) % 2 + x * y % 3) % 2 == 0,
                    };
                    if invert && !self.function[y][x] {
                        self.modules[y][x] ^= true;
                    }
                }
            }
        }

        /// The penalty score as the web's copy of Nayuki's generator counts it
        /// (runs of five or more, 2×2 blocks, finder-like 1:1:3:1:1 runs of
        /// eleven, dark balance).
        fn penalty(&self) -> usize {
            const N1: usize = 3;
            const N2: usize = 3;
            const N3: usize = 40;
            const N4: usize = 10;
            let size = self.size;
            let at = |pass: usize, a: usize, b: usize| {
                if pass == 0 {
                    self.modules[a][b]
                } else {
                    self.modules[b][a]
                }
            };
            let mut result = 0;
            for pass in 0..2 {
                for a in 0..size {
                    let (mut run, mut color, mut bits) = (0usize, false, 0u32);
                    for b in 0..size {
                        let m = at(pass, a, b);
                        if b == 0 || m != color {
                            color = m;
                            run = 1;
                        } else {
                            run += 1;
                            if run == 5 {
                                result += N1;
                            } else if run > 5 {
                                result += 1;
                            }
                        }
                        bits = (bits << 1) & 2047 | u32::from(m);
                        if b >= 10 && (bits == 93 || bits == 1488) {
                            result += N3;
                        }
                    }
                }
            }
            for y in 0..size - 1 {
                for x in 0..size - 1 {
                    let c = self.modules[y][x];
                    if c == self.modules[y][x + 1]
                        && c == self.modules[y + 1][x]
                        && c == self.modules[y + 1][x + 1]
                    {
                        result += N2;
                    }
                }
            }
            let dark: usize = self
                .modules
                .iter()
                .map(|r| r.iter().filter(|&&m| m).count())
                .sum();
            let total = size * size;
            let k = (dark * 20).abs_diff(total * 10).div_ceil(total) - 1;
            result + k * N4
        }
    }
}

//! Managing a server's parts and a channel's state, ported 1:1 from
//! `components/modal/modals/`: `CreateCategory`, `DeleteCategory`,
//! `ChannelInfo`, `ChannelToggleMature`, `CreateRole`, `DeleteRole`,
//! `DeleteEmoji`, `EditEmoji`, `CreateThread` and `AddMembersToGroup`.
//!
//! Every dialog draws itself with the shared [`frame::Frame`] (the web's
//! `Dialog.tsx`). The web's `showError` (an error dialog over this one) is
//! shown as the frame's inline error line, so the dialog and what was typed
//! stay.

use std::collections::BTreeSet;
use std::ops::Range;
use std::rc::Rc;

use gpui::{
    AnyElement, App, AppContext, Context, Entity, InteractiveElement, IntoElement, ParentElement,
    Render, SharedString, StatefulInteractiveElement, Styled, Subscription, Window, div,
    prelude::FluentBuilder, px, uniform_list,
};
use gpui_component::{
    WindowExt as _,
    input::{InputEvent, InputState, TextareaState},
    v_flex,
};
use gpui_kit_assets::IconName as L;
use serde_json::json;
use zrzur_core::models as v0;
use zrzur_i18n::t;

use super::call;
use super::frame::{self, Action, ActionVariant, Frame, Size};
use crate::state::{AppState, Route};
use crate::ui::avatar::{avatar, user_avatar};
use crate::ui::markdown::{self, Ctx};
use crate::ui::settings::parts::{self, hrow};
use crate::ui::{arg, colors, tf};

type Callback = Rc<dyn Fn(&mut Window, &mut App)>;
type IdCallback = Rc<dyn Fn(String, &mut Window, &mut App)>;

/// `Form2.TextField` with `maxlength`: typing past the limit is cut off, as
/// the browser does for `maxlength`.
fn limit(input: &Entity<InputState>, max: usize, window: &mut Window, cx: &mut App) {
    let value = input.read(cx).value().to_string();
    if value.chars().count() > max {
        let cut: String = value.chars().take(max).collect();
        input.update(cx, |s, cx| s.set_value(cut, window, cx));
    }
}

/// `limit` for a textarea.
fn limit_area(input: &Entity<TextareaState>, max: usize, window: &mut Window, cx: &mut App) {
    let value = input.read(cx).value().to_string();
    if value.chars().count() > max {
        let cut: String = value.chars().take(max).collect();
        input.update(cx, |s, cx| s.set_value(cut, window, cx));
    }
}

/// The web's `TextField` with `rows={4}` (a textarea): the label (13
/// medium, primary when focused), then the box (radius 10, 10 14 padding,
/// `--z-field-bg`, 1px `--z-field-border`, the accent border on focus).
pub(crate) fn textarea_field(
    window: &Window,
    cx: &App,
    label: String,
    input: &Entity<TextareaState>,
) -> gpui::Div {
    let p = colors(cx);
    v_flex()
        .w_full()
        .gap(px(8.))
        .child(frame::field_label(&p, label))
        .child(crate::ui::kit::text_field::textarea_field(
            ("area", input.entity_id()),
            input,
            crate::ui::kit::text_field::FieldLook::default(),
            window,
            cx,
        ))
}

/// A new id for a category, as the web's `ulid()`: 48 bits of time and 80
/// random bits in Crockford base 32.
fn ulid() -> String {
    use std::hash::{BuildHasher, Hasher};
    const ABC: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let rand = |salt: u64| {
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u64(salt);
        h.write_u128(ms);
        h.finish() as u128
    };
    let random = ((rand(1) << 64) | rand(2)) & ((1u128 << 80) - 1);
    let mut n = ((ms & ((1u128 << 48) - 1)) << 80) | random;
    let mut out = [0u8; 26];
    for c in out.iter_mut().rev() {
        *c = ABC[(n & 31) as usize];
        n >>= 5;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn server_of_channel(state: &AppState, channel: &str) -> Option<String> {
    match state.store.channels.get(channel) {
        Some(v0::Channel::TextChannel { server, .. }) => Some(server.clone()),
        _ => None,
    }
}

// ------------------------------------------------- one-name forms

/// What a one-field form makes or changes.
enum NameKind {
    /// `CreateCategory`
    Category { server: String },
    /// `CreateRole`; `callback` gets the new role's id
    Role {
        server: String,
        callback: IdCallback,
    },
    /// `EditEmoji`
    Emoji { id: String },
    /// The status line of a voice room; an empty one clears it
    VoiceStatus { channel: String },
}

impl NameKind {
    fn lengths(&self) -> std::ops::RangeInclusive<usize> {
        match self {
            NameKind::VoiceStatus { .. } => 0..=100,
            _ => 1..=NAME_MAX,
        }
    }
}

/// `CreateCategory`, `CreateRole` and `EditEmoji`: one name field, 1 to 32.
pub struct NameForm {
    state: Entity<AppState>,
    kind: NameKind,
    name: Entity<InputState>,
    busy: bool,
    error: Option<String>,
    _subs: Vec<Subscription>,
}

const NAME_MAX: usize = 32;

fn open_name_form(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    kind: NameKind,
    initial: String,
) -> Entity<NameForm> {
    let view = cx.new(|cx| {
        let name = cx.new(|cx| InputState::new(window, cx).default_value(initial));
        let subs = vec![cx.subscribe_in(
            &name,
            window,
            |this: &mut NameForm, input, ev: &InputEvent, window, cx| match ev {
                InputEvent::Change => {
                    limit(input, *this.kind.lengths().end(), window, cx);
                    cx.notify();
                }
                InputEvent::PressEnter { .. } => this.submit(window, cx),
                _ => {}
            },
        )];
        NameForm {
            state: state.clone(),
            kind,
            name,
            busy: false,
            error: None,
            _subs: subs,
        }
    });
    let creation = !matches!(view.read(cx).kind, NameKind::Emoji { .. });
    frame::open(
        window,
        cx,
        if creation { frame::CARD } else { Size::Md },
        false,
        view.clone(),
    );
    view.read(cx)
        .name
        .clone()
        .update(cx, |s, cx| s.focus(window, cx));
    super::dev_view(cx, &view, NameForm::dev);
    view
}

/// "Create a new category" in `server`.
pub fn open_create_category(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    server: &str,
) -> Entity<NameForm> {
    open_name_form(
        window,
        cx,
        state,
        NameKind::Category {
            server: server.to_owned(),
        },
        String::new(),
    )
}

/// "Create role" in `server`; `callback` gets the new role's id (the web's
/// `callback`, e.g. to open the role's settings).
pub fn open_create_role(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    server: &str,
    callback: impl Fn(String, &mut Window, &mut App) + 'static,
) -> Entity<NameForm> {
    let kind = NameKind::Role {
        server: server.to_owned(),
        callback: Rc::new(callback),
    };
    open_name_form(window, cx, state, kind, String::new())
}

/// "Set room status" of the voice room `channel`.
pub fn open_voice_status(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    channel: &str,
) -> Entity<NameForm> {
    let now = state
        .read(cx)
        .store
        .voice_status
        .get(channel)
        .cloned()
        .unwrap_or_default();
    open_name_form(
        window,
        cx,
        state,
        NameKind::VoiceStatus {
            channel: channel.to_owned(),
        },
        now,
    )
}

/// "Rename emoji" for the custom emoji `emoji`.
pub fn open_edit_emoji(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    emoji: &str,
) -> Entity<NameForm> {
    let name = state
        .read(cx)
        .store
        .emojis
        .get(emoji)
        .map(|e| e.name.clone())
        .unwrap_or_default();
    open_name_form(
        window,
        cx,
        state,
        NameKind::Emoji {
            id: emoji.to_owned(),
        },
        name,
    )
}

impl NameForm {
    /// Development commands: `type <text>`, `ok`.
    pub fn dev(&mut self, cmd: &str, arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            "type" => self
                .name
                .update(cx, |s, cx| s.set_value(arg.to_owned(), window, cx)),
            "ok" => self.submit(window, cx),
            _ => {}
        }
        cx.notify();
    }

    /// `Form2.canSubmit`: required and within `minlength`/`maxlength`.
    fn can_submit(&self, cx: &App) -> bool {
        let n = self.name.read(cx).value().chars().count();
        !self.busy && self.kind.lengths().contains(&n)
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_submit(cx) {
            return;
        }
        let name = self.name.read(cx).value().to_string();
        self.busy = true;
        self.error = None;
        cx.notify();
        match &self.kind {
            NameKind::Category { server } => {
                let server = server.clone();
                // the server's categories, plus the new one at the end
                let mut categories = self
                    .state
                    .read(cx)
                    .store
                    .servers
                    .get(&server)
                    .and_then(|s| s.categories.as_ref())
                    .and_then(|c| serde_json::to_value(c).ok())
                    .and_then(|v| v.as_array().cloned())
                    .unwrap_or_default();
                categories.push(json!({ "id": ulid(), "title": name, "channels": [] }));
                let Ok(body) = serde_json::from_value::<v0::DataEditServer>(
                    json!({ "categories": categories }),
                ) else {
                    self.busy = false;
                    return;
                };
                call(
                    &self.state,
                    window,
                    cx,
                    move |api| async move { api.edit_server(&server, &body).await },
                    Self::done,
                );
            }
            NameKind::Role { server, callback } => {
                let server = server.clone();
                let callback = callback.clone();
                let Ok(body) =
                    serde_json::from_value::<v0::DataCreateRole>(json!({ "name": name }))
                else {
                    self.busy = false;
                    return;
                };
                call(
                    &self.state,
                    window,
                    cx,
                    move |api| async move { api.create_role(&server, &body).await },
                    move |this: &mut Self, r, window, cx| {
                        this.busy = false;
                        match r {
                            Ok(role) => {
                                callback(role.id, window, cx);
                                window.close_dialog(cx);
                            }
                            Err(e) => this.error = Some(e),
                        }
                        cx.notify();
                    },
                );
            }
            NameKind::Emoji { id } => {
                let id = id.clone();
                let Ok(body) = serde_json::from_value::<v0::DataEditEmoji>(json!({ "name": name }))
                else {
                    self.busy = false;
                    return;
                };
                call(
                    &self.state,
                    window,
                    cx,
                    move |api| async move { api.edit_emoji(&id, &body).await },
                    Self::done,
                );
            }
            NameKind::VoiceStatus { channel } => {
                let channel = channel.clone();
                call(
                    &self.state,
                    window,
                    cx,
                    move |api| async move { api.set_voice_status(&channel, name.trim()).await },
                    Self::done,
                );
            }
        }
    }

    fn done<T>(this: &mut Self, r: Result<T, String>, window: &mut Window, cx: &mut Context<Self>) {
        this.busy = false;
        match r {
            Ok(_) => window.close_dialog(cx),
            Err(e) => this.error = Some(e),
        }
        cx.notify();
    }
}

impl Render for NameForm {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (id, title, label, cta, creation) = match &self.kind {
            NameKind::Category { .. } => (
                "create-category",
                t("Create a new category"),
                t("Name"),
                t("Create"),
                true,
            ),
            NameKind::Role { .. } => (
                "create-role",
                t("Create role"),
                t("Role name"),
                t("Create"),
                true,
            ),
            NameKind::Emoji { .. } => (
                "edit-emoji",
                t("Rename emoji"),
                t("Emoji name"),
                t("Change"),
                false,
            ),
            NameKind::VoiceStatus { .. } => (
                "voice-status",
                t("Set room status"),
                t("What are you doing in here?"),
                t("Save"),
                true,
            ),
        };
        let weak = cx.weak_entity();
        let line = match &self.kind {
            NameKind::Category { .. } => t("A place for channels that belong together."),
            NameKind::Role { .. } => t("Its colour and permissions come next, in the settings."),
            NameKind::Emoji { .. } => "".into(),
            NameKind::VoiceStatus { .. } => {
                t("Everyone who sees the room reads it. It goes when the last person leaves.")
            }
        };
        let most = *self.kind.lengths().end();
        let field = if creation {
            frame::card_field(window, cx, label.into_owned(), &self.name, most)
        } else {
            frame::text_field(
                window,
                cx,
                Some(label.into_owned().into()),
                &self.name,
                Some(most),
            )
            .into_any_element()
        };
        let frame = Frame::new(id)
            .title(title.into_owned())
            .when(creation, |f| f.description(line.into_owned()))
            .disabled(self.busy)
            .error(self.error.clone())
            .action(if creation {
                Action::cancel().variant(ActionVariant::Text)
            } else {
                Action::close()
            })
            .action(
                Action::new(cta.into_owned())
                    .disabled(!self.can_submit(cx))
                    .loading(self.busy)
                    .on_click(move |window, cx| {
                        weak.update(cx, |this, cx| this.submit(window, cx)).ok();
                    }),
            );
        let frame = if creation { frame.creation() } else { frame };
        // `EditEmoji` wraps its field in a Column and a Row; `CreateRole` in a Column
        frame.child(frame::column().child(field))
    }
}

// ------------------------------------------------ confirmations

/// What a confirmation does.
enum ConfirmKind {
    /// `DeleteCategory`
    DeleteCategory {
        server: String,
        category: String,
        on_deleted: Option<Callback>,
    },
    /// `DeleteRole`
    DeleteRole {
        server: String,
        role: String,
        name: String,
        cb: Callback,
    },
    /// `DeleteEmoji`
    DeleteEmoji { id: String, name: String },
    /// `ChannelToggleMature`
    ToggleMature { channel: String, mature: bool },
}

/// `DeleteCategory`, `DeleteRole`, `DeleteEmoji` and `ChannelToggleMature`:
/// a sentence and one action that runs a call.
pub struct Confirm {
    state: Entity<AppState>,
    kind: ConfirmKind,
    busy: bool,
    error: Option<String>,
}

fn open_confirm(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    kind: ConfirmKind,
    size: Size,
) -> Entity<Confirm> {
    let view = cx.new(|_| Confirm {
        state: state.clone(),
        kind,
        busy: false,
        error: None,
    });
    frame::open(window, cx, size, false, view.clone());
    super::dev_view(cx, &view, Confirm::dev);
    view
}

/// "Delete category" for `category` of `server`; `on_deleted` runs once
/// it is gone (the web's `onDeleted`).
pub fn open_delete_category(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    server: &str,
    category: &str,
    on_deleted: Option<Box<dyn Fn(&mut Window, &mut App)>>,
) -> Entity<Confirm> {
    let kind = ConfirmKind::DeleteCategory {
        server: server.to_owned(),
        category: category.to_owned(),
        on_deleted: on_deleted.map(Rc::from),
    };
    open_confirm(window, cx, state, kind, Size::Sm)
}

/// "Delete <role>?" for `role` of `server`; `cb` runs once it is gone.
pub fn open_delete_role(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    server: &str,
    role: &str,
    cb: impl Fn(&mut Window, &mut App) + 'static,
) -> Entity<Confirm> {
    let name = state
        .read(cx)
        .store
        .servers
        .get(server)
        .and_then(|s| s.roles.get(role))
        .map(|r| r.name.clone())
        .unwrap_or_default();
    let kind = ConfirmKind::DeleteRole {
        server: server.to_owned(),
        role: role.to_owned(),
        name,
        cb: Rc::new(cb),
    };
    open_confirm(window, cx, state, kind, Size::Sm)
}

/// "Delete :name:?" for the custom emoji `emoji`.
pub fn open_delete_emoji(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    emoji: &str,
) -> Entity<Confirm> {
    let name = state
        .read(cx)
        .store
        .emojis
        .get(emoji)
        .map(|e| e.name.clone())
        .unwrap_or_default();
    open_confirm(
        window,
        cx,
        state,
        ConfirmKind::DeleteEmoji {
            id: emoji.to_owned(),
            name,
        },
        Size::Sm,
    )
}

/// "Mark / Unmark this channel as mature?" for `channel`.
pub fn open_channel_toggle_mature(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    channel: &str,
) -> Entity<Confirm> {
    let mature = match state.read(cx).store.channels.get(channel) {
        Some(v0::Channel::TextChannel { nsfw, .. } | v0::Channel::Group { nsfw, .. }) => *nsfw,
        _ => false,
    };
    open_confirm(
        window,
        cx,
        state,
        ConfirmKind::ToggleMature {
            channel: channel.to_owned(),
            mature,
        },
        Size::Md,
    )
}

impl Confirm {
    /// Development command: `ok`.
    pub fn dev(&mut self, cmd: &str, _arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        if cmd == "ok" {
            self.run(window, cx);
        }
    }

    fn run(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.error = None;
        cx.notify();
        match &self.kind {
            ConfirmKind::DeleteCategory {
                server,
                category,
                on_deleted,
            } => {
                let server = server.clone();
                let categories: Vec<serde_json::Value> = self
                    .state
                    .read(cx)
                    .store
                    .servers
                    .get(&server)
                    .and_then(|s| s.categories.as_ref())
                    .map(|c| {
                        c.iter()
                            .filter(|c| c.id != *category)
                            .filter_map(|c| serde_json::to_value(c).ok())
                            .collect()
                    })
                    .unwrap_or_default();
                let Ok(body) = serde_json::from_value::<v0::DataEditServer>(
                    json!({ "categories": categories }),
                ) else {
                    self.busy = false;
                    return;
                };
                let after = on_deleted.clone();
                call(
                    &self.state,
                    window,
                    cx,
                    move |api| async move { api.edit_server(&server, &body).await },
                    move |this: &mut Self, r, window, cx| {
                        this.finish(r.map(|_| ()), after, window, cx)
                    },
                );
            }
            ConfirmKind::DeleteRole {
                server, role, cb, ..
            } => {
                let (server, role) = (server.clone(), role.clone());
                let after = Some(cb.clone());
                call(
                    &self.state,
                    window,
                    cx,
                    move |api| async move { api.delete_role(&server, &role).await },
                    move |this: &mut Self, r, window, cx| this.finish(r, after, window, cx),
                );
            }
            ConfirmKind::DeleteEmoji { id, .. } => {
                let id = id.clone();
                call(
                    &self.state,
                    window,
                    cx,
                    move |api| async move { api.delete_emoji(&id).await },
                    move |this: &mut Self, r, window, cx| this.finish(r, None, window, cx),
                );
            }
            ConfirmKind::ToggleMature { channel, mature } => {
                let channel = channel.clone();
                let Ok(body) =
                    serde_json::from_value::<v0::DataEditChannel>(json!({ "nsfw": !*mature }))
                else {
                    self.busy = false;
                    return;
                };
                call(
                    &self.state,
                    window,
                    cx,
                    move |api| async move { api.edit_channel(&channel, &body).await },
                    move |this: &mut Self, r, window, cx| {
                        let r = r.map(|ch| {
                            this.state.update(cx, |s, cx| s.upsert_channel(ch, cx));
                        });
                        this.finish(r, None, window, cx)
                    },
                );
            }
        }
    }

    /// The web's Dialog closes once the action's promise resolves; on an
    /// error it stays (and `showError` tells why).
    fn finish(
        &mut self,
        r: Result<(), String>,
        after: Option<Callback>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.busy = false;
        match r {
            Ok(()) => {
                if let Some(f) = after {
                    f(window, cx);
                }
                window.close_dialog(cx);
            }
            Err(e) => self.error = Some(e),
        }
        cx.notify();
    }
}

impl Render for Confirm {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let weak = cx.weak_entity();
        let run = move |window: &mut Window, cx: &mut App| {
            weak.update(cx, |this, cx| this.run(window, cx)).ok();
        };
        let busy = self.busy;
        let delete = || {
            Action::new(t("Delete").into_owned())
                .icon(L::Trash)
                .variant(ActionVariant::Destructive)
                .loading(busy)
        };
        let (frame, body): (Frame, String) = match &self.kind {
            ConfirmKind::DeleteCategory { .. } => (
                Frame::new("delete-category")
                    .danger()
                    .title(t("Delete category").into_owned())
                    .action(Action::cancel())
                    .action(delete().on_click(run)),
                t("Its channels stay, and the same people keep seeing them. Once the category is deleted, there's no going back.")
                    .into_owned(),
            ),
            ConfirmKind::DeleteRole { name, .. } => (
                Frame::new("delete-role")
                    .danger()
                    .title(tf("Delete {0}?", &[arg(name.clone())]))
                    .action(Action::cancel())
                    .action(delete().on_click(run)),
                t("Once it's deleted, there's no going back.").into_owned(),
            ),
            ConfirmKind::DeleteEmoji { name, .. } => (
                Frame::new("delete-emoji")
                    .danger()
                    .title(tf("Delete :{0}:?", &[arg(name.clone())]))
                    .action(Action::cancel())
                    .action(delete().on_click(run)),
                t("Deleting this emoji will disallow future use. All past uses will remain.").into_owned(),
            ),
            ConfirmKind::ToggleMature { mature, .. } => {
                let (title, cta, body) = if *mature {
                    (
                        t("Unmark this channel as mature?").into_owned(),
                        t("Unmark as mature").into_owned(),
                        // `<wbr />` is only a place the line may break
                        super::plain(&t(
                            "Users will no longer be asked to confirm their age before joining this channel.<0/> Please ensure the content is appropriate for all ages.",
                        ))
                        .replace('\n', ""),
                    )
                } else {
                    (
                        t("Mark this channel as mature?").into_owned(),
                        t("Mark as mature").into_owned(),
                        t("Users will be asked to confirm their age before joining this channel.").into_owned(),
                    )
                };
                (
                    Frame::new("channel-mature")
                        .title(title)
                        .action(Action::new(t("Keep as is").into_owned()))
                        .action(Action::new(cta).loading(busy).on_click(run)),
                    body,
                )
            }
        };
        frame
            .disabled(busy)
            .error(self.error.clone())
            .description(body)
    }
}

// ---------------------------------------------------- channel info

/// `ChannelInfo`: the channel's name and its description as markdown.
pub struct ChannelInfo {
    state: Entity<AppState>,
    channel: String,
    doc: zrzur_markdown::Document,
}

/// "#name" with the description of `channel`.
pub fn open_channel_info(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    channel: &str,
) -> Entity<ChannelInfo> {
    let description = match state.read(cx).store.channels.get(channel) {
        Some(
            v0::Channel::TextChannel { description, .. } | v0::Channel::Group { description, .. },
        ) => description.clone().unwrap_or_default(),
        _ => String::new(),
    };
    let view = cx.new(|_| ChannelInfo {
        state: state.clone(),
        channel: channel.to_owned(),
        doc: zrzur_markdown::parse(&description),
    });
    frame::open(window, cx, Size::Md, false, view.clone());
    view
}

impl Render for ChannelInfo {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let s = self.state.read(cx);
        let (name, server) = match s.store.channels.get(&self.channel) {
            Some(v0::Channel::TextChannel { name, server, .. }) => {
                (name.clone(), Some(server.as_str()))
            }
            Some(v0::Channel::Group { name, .. }) => (name.clone(), None),
            _ => (String::new(), None),
        };
        let ctx = Ctx {
            store: &s.store,
            server,
            p: &p,
            key: &self.channel,
        };
        let body = markdown::render(&ctx, &self.doc);
        Frame::new("channel-info")
            .title(if crate::ui::voice_channel::is_voice(s, &self.channel) {
                name
            } else {
                format!("#{name}")
            })
            .action(Action::close())
            // no description: no empty room under the name
            .children((!self.doc.blocks.is_empty()).then(|| div().w_full().child(body)))
    }
}

// --------------------------------------------------- create thread

/// `CreateThread`: start a thread in a channel (from a message, or with a
/// first message), or a post in a forum: a title, the text and its tags.
pub struct CreateThread {
    state: Entity<AppState>,
    channel: String,
    message: Option<String>,
    name: Entity<InputState>,
    content: Entity<TextareaState>,
    tags: Vec<String>,
    busy: bool,
    error: Option<String>,
    _subs: Vec<Subscription>,
}

const THREAD_NAME_MAX: usize = 100;
/// How tall the tags of a forum post get: three rows.
pub const TAGS_ROOM: f32 = 112.;
const THREAD_TEXT_MAX: usize = 2000;

/// "Start a thread" (a text channel) or "New post" (a forum) in `channel`;
/// `message` starts it from that message, `name` is a suggested name.
pub fn open_create_thread(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    channel: &str,
    message: Option<String>,
    name: Option<String>,
) -> Entity<CreateThread> {
    let view = cx.new(|cx| {
        let name = cx.new(|cx| InputState::new(window, cx).default_value(name.unwrap_or_default()));
        let content = cx.new(|cx| {
            TextareaState::new(window, cx)
                .spell_checker(crate::ui::spellcheck::checker())
                .auto_grow(4, 4)
        });
        let subs = vec![
            cx.subscribe_in(
                &name,
                window,
                |this: &mut CreateThread, input, ev: &InputEvent, window, cx| match ev {
                    InputEvent::Change => {
                        limit(input, THREAD_NAME_MAX, window, cx);
                        cx.notify();
                    }
                    InputEvent::PressEnter { .. } => this.submit(window, cx),
                    _ => {}
                },
            ),
            cx.subscribe_in(
                &content,
                window,
                |_: &mut CreateThread, input, ev: &InputEvent, window, cx| {
                    if let InputEvent::Change = ev {
                        limit_area(input, THREAD_TEXT_MAX, window, cx);
                        cx.notify();
                    }
                },
            ),
        ];
        CreateThread {
            state: state.clone(),
            channel: channel.to_owned(),
            message,
            name,
            content,
            tags: vec![],
            busy: false,
            error: None,
            _subs: subs,
        }
    });
    frame::open(window, cx, frame::CARD, false, view.clone());
    view.read(cx)
        .name
        .clone()
        .update(cx, |s, cx| s.focus(window, cx));
    super::dev_view(cx, &view, CreateThread::dev);
    view
}

/// `validTagEmoji`: a custom emoji id, or a short Unicode emoji; plain text
/// saved before that rule shows no emoji.
fn valid_tag_emoji(emoji: Option<&str>) -> Option<String> {
    let e = emoji.filter(|e| !e.is_empty())?;
    let custom = e.len() == 26
        && e.chars().all(
            |c| matches!(c, '0'..='9' | 'A'..='H' | 'J' | 'K' | 'M' | 'N' | 'P'..='T' | 'V'..='Z'),
        );
    if custom {
        return Some(e.to_owned());
    }
    let ok = e.chars().count() <= 16
        && e.chars().any(|c| !c.is_ascii())
        && !e.chars().any(|c| {
            c.is_ascii_alphabetic() || c.is_whitespace() || (c as u32) < 0x20 || c as u32 == 0x7F
        });
    ok.then(|| e.to_owned())
}

impl CreateThread {
    /// Development commands: `type <name>`, `text <first message>`,
    /// `tag <id>`, `ok`.
    pub fn dev(&mut self, cmd: &str, arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            "type" => self
                .name
                .update(cx, |s, cx| s.set_value(arg.to_owned(), window, cx)),
            "text" => self
                .content
                .update(cx, |s, cx| s.set_value(arg.to_owned(), window, cx)),
            "tag" => self.toggle_tag(arg),
            "ok" => self.submit(window, cx),
            _ => {}
        }
        cx.notify();
    }

    fn forum(&self, cx: &App) -> Option<v0::ForumInformation> {
        match self.state.read(cx).store.channels.get(&self.channel) {
            Some(v0::Channel::TextChannel { forum, .. }) => forum.clone(),
            _ => None,
        }
    }

    fn toggle_tag(&mut self, id: &str) {
        if let Some(i) = self.tags.iter().position(|t| t == id) {
            self.tags.remove(i);
        } else {
            self.tags.push(id.to_owned());
        }
    }

    fn tags_missing(&self, forum: Option<&v0::ForumInformation>) -> bool {
        forum.is_some_and(|f| f.require_tag) && self.tags.is_empty()
    }

    /// `Form2.canSubmit` (name required; the text too in a forum) and the tags.
    fn can_submit(&self, cx: &App) -> bool {
        let forum = self.forum(cx);
        let name = self.name.read(cx).value().chars().count();
        let content = self.content.read(cx).value().chars().count();
        !self.busy
            && (1..=THREAD_NAME_MAX).contains(&name)
            && content <= THREAD_TEXT_MAX
            && (forum.is_none() || content > 0)
            && !self.tags_missing(forum.as_ref())
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_submit(cx) {
            return;
        }
        let forum = self.forum(cx).is_some();
        let content = self.content.read(cx).value().trim().to_owned();
        let Ok(body) = serde_json::from_value::<v0::DataCreateThread>(json!({
            "name": self.name.read(cx).value().trim(),
            "message": self.message,
            "content": if content.is_empty() { None } else { Some(content) },
            "tags": if forum { self.tags.clone() } else { vec![] },
        })) else {
            return;
        };
        self.busy = true;
        self.error = None;
        cx.notify();
        let channel = self.channel.clone();
        call(
            &self.state,
            window,
            cx,
            move |api| async move { api.create_thread(&channel, &body).await },
            move |this: &mut Self, r, window, cx| {
                this.busy = false;
                match r {
                    Ok(thread) => {
                        let id = thread.id().to_owned();
                        let server = server_of_channel(this.state.read(cx), &this.channel);
                        let beside = !forum;
                        this.state.update(cx, |s, cx| {
                            s.upsert_channel(thread, cx);
                            // the web opens a forum post as a page
                            if !beside && let Some(server) = server {
                                s.navigate(
                                    Route::Channel {
                                        server,
                                        channel: id.clone(),
                                    },
                                    cx,
                                );
                            }
                        });
                        window.close_dialog(cx);
                        // and a thread beside its channel (ui/panels)
                        if beside {
                            crate::ui::panels::open_thread(
                                &this.state,
                                &this.channel,
                                &id,
                                window,
                                cx,
                            );
                        }
                    }
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }
}

/// `Tag` of `ForumTag.ts`: a pill that switches on and off.
fn tag_pill(
    p: &crate::theme::Palette,
    id: SharedString,
    pressed: bool,
    content: AnyElement,
) -> gpui::Stateful<gpui::Div> {
    let hover = p.slate1;
    hrow()
        .id(id)
        .items_center()
        .gap(px(6.))
        .min_h(px(32.))
        .px(px(12.))
        .py(px(4.))
        .rounded_full()
        .border_1()
        .border_color(if pressed {
            p.accent
        } else {
            parts::border_subtle()
        })
        .bg(if pressed {
            p.accent.opacity(0.2)
        } else {
            p.card
        })
        .text_color(p.fg_primary)
        .text_size(px(13.))
        .cursor_pointer()
        .when(!pressed, move |d| d.hover(move |s| s.bg(hover)))
        .child(content)
}

impl Render for CreateThread {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let forum = self.forum(cx);
        let is_forum = forum.is_some();
        let mut fields = v_flex().w_full().gap(px(16.)).child(frame::card_field(
            window,
            cx,
            if is_forum {
                t("Title")
            } else {
                t("Thread name")
            }
            .into_owned(),
            &self.name,
            THREAD_NAME_MAX,
        ));
        if self.message.is_none() {
            let words = if is_forum {
                t("Post text")
            } else {
                t("First message (optional)")
            };
            fields = fields.child(super::event_parts::labelled(
                &p,
                words.into_owned(),
                false,
                crate::ui::kit::text_field::textarea_field(
                    "thread-content",
                    &self.content,
                    crate::ui::kit::text_field::FieldLook::default(),
                    window,
                    cx,
                ),
            ));
        }
        if let Some(f) = forum.as_ref().filter(|f| !f.tags.is_empty()) {
            let legend = if f.require_tag {
                t("Tags (choose at least one)")
            } else {
                t("Tags")
            };
            let mut pills = Vec::new();
            for tag in &f.tags {
                let id = tag.id.clone();
                let pressed = self.tags.contains(&tag.id);
                let content = hrow()
                    .gap(px(6.))
                    .when_some(valid_tag_emoji(tag.emoji.as_deref()), |d, e| d.child(e))
                    .child(tag.name.clone())
                    .into_any_element();
                pills.push(
                    tag_pill(
                        &p,
                        SharedString::from(format!("thread-tag-{}", tag.id)),
                        pressed,
                        content,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.toggle_tag(&id);
                        cx.notify();
                    })),
                );
            }
            fields = fields.child(
                v_flex()
                    .w_full()
                    .child(super::event_parts::label(&p, legend.into_owned(), false).mb(px(8.)))
                    // a forum may have many tags: they scroll by themselves
                    .child(super::event_parts::own_list(
                        "thread-tags",
                        TAGS_ROOM,
                        hrow().w_full().flex_wrap().gap(px(8.)).children(pills),
                    )),
            );
        }
        let weak = cx.weak_entity();
        Frame::new("create-thread")
            .title(
                if is_forum {
                    t("New post")
                } else {
                    t("Start a thread")
                }
                .into_owned(),
            )
            .description(
                if is_forum {
                    t("Everyone in the forum can read it and answer.")
                } else {
                    t("Its own conversation beside the channel.")
                }
                .into_owned(),
            )
            .creation()
            .disabled(self.busy)
            .error(self.error.clone())
            .action(Action::cancel().variant(ActionVariant::Text))
            .action(
                Action::new(
                    if is_forum {
                        t("Post")
                    } else {
                        t("Start thread")
                    }
                    .into_owned(),
                )
                .disabled(!self.can_submit(cx))
                .loading(self.busy)
                .on_click(move |window, cx| {
                    weak.update(cx, |this, cx| this.submit(window, cx)).ok();
                }),
            )
            .child(fields)
    }
}

// ----------------------------------------------- add members to group

/// `AddMembersToGroup`: friends not in the group, searched and picked.
pub struct AddMembers {
    state: Entity<AppState>,
    group: String,
    search: Entity<InputState>,
    picked: BTreeSet<String>,
    busy: bool,
    error: Option<String>,
    _subs: Vec<Subscription>,
}

/// "Add friends to group" for the group `group`.
pub fn open_add_members(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    group: &str,
) -> Entity<AddMembers> {
    let view = cx.new(|cx| {
        let search = cx.new(|cx| {
            InputState::new(window, cx).placeholder(t("Search for users...").into_owned())
        });
        let subs = vec![cx.subscribe_in(
            &search,
            window,
            |_: &mut AddMembers, _, ev: &InputEvent, _, cx| {
                if let InputEvent::Change = ev {
                    cx.notify();
                }
            },
        )];
        AddMembers {
            state: state.clone(),
            group: group.to_owned(),
            search,
            picked: BTreeSet::new(),
            busy: false,
            error: None,
            _subs: subs,
        }
    });
    // `minWidth={420}` inside the default md (440)
    frame::open(window, cx, Size::Md, false, view.clone());
    view.read(cx)
        .search
        .clone()
        .update(cx, |s, cx| s.focus(window, cx));
    super::dev_view(cx, &view, AddMembers::dev);
    view
}

const ROW_HEIGHT: f32 = 48.;

impl AddMembers {
    /// Development commands: `search <text>`, `pick <user>`, `ok`.
    pub fn dev(&mut self, cmd: &str, arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            "search" => self
                .search
                .update(cx, |s, cx| s.set_value(arg.to_owned(), window, cx)),
            "pick" => self.toggle(arg),
            "ok" => self.submit(window, cx),
            _ => {}
        }
        cx.notify();
    }

    fn toggle(&mut self, user: &str) {
        if !self.picked.remove(user) {
            self.picked.insert(user.to_owned());
        }
    }

    /// Friends who are not in the group, matching the search, by name.
    fn users(&self, cx: &App) -> Vec<(String, String)> {
        let s = self.state.read(cx);
        let recipients: Vec<String> = match s.store.channels.get(&self.group) {
            Some(v0::Channel::Group { recipients, .. }) => recipients.clone(),
            _ => vec![],
        };
        let query = self.search.read(cx).value().trim().to_lowercase();
        let mut out: Vec<(String, String)> = s
            .store
            .friends()
            .into_iter()
            .filter(|u| !recipients.contains(&u.id))
            .map(|u| {
                (
                    u.id.clone(),
                    crate::ui::people::name_in(&s.store, &u.id, None),
                    u.username.clone(),
                )
            })
            .filter(|(_, name, username)| {
                query.is_empty()
                    || name.to_lowercase().contains(&query)
                    || username.to_lowercase().contains(&query)
            })
            .map(|(id, name, _)| (id, name))
            .collect();
        out.sort_by_cached_key(|(_, name)| name.to_lowercase());
        out
    }

    /// (lane features) web `AddMembersToGroup`: every picked friend is
    /// asked for, one failure does not stop the rest; someone already in
    /// the group counts as added. The group is read again afterwards so the
    /// app's member list matches the server's. Failures name the person
    /// and the server's reason.
    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy || self.picked.is_empty() {
            return;
        }
        let users: Vec<(String, String)> = {
            let s = self.state.read(cx);
            self.picked
                .iter()
                .map(|id| (id.clone(), crate::ui::people::name_in(&s.store, id, None)))
                .collect()
        };
        let group = self.group.clone();
        self.busy = true;
        self.error = None;
        cx.notify();
        call(
            &self.state,
            window,
            cx,
            move |api| async move {
                let mut failed: Vec<(String, String)> = vec![];
                for (user, name) in users {
                    if let Err(e) = api.add_group_member(&group, &user).await {
                        if e.kind().as_deref() == Some("AlreadyInGroup") {
                            continue;
                        }
                        log::warn!("add to group: {:?} {:?}", e.status(), e.kind());
                        failed.push((name, reason(&e)));
                    }
                }
                let fresh = api.channel(&group).await.ok();
                Ok((failed, fresh))
            },
            |this: &mut Self, r, window, cx| {
                this.busy = false;
                match r {
                    Ok((failed, fresh)) => {
                        if let Some(c) = fresh {
                            let id = c.id().to_owned();
                            this.state.update(cx, |s, cx| {
                                s.store.channels.insert(id, c);
                                cx.notify();
                            });
                        }
                        if failed.is_empty() {
                            window.close_dialog(cx);
                        } else {
                            this.picked.clear();
                            this.error = Some(
                                // (put in visual order, so an Arabic line reads right to left)
                                failed
                                    .into_iter()
                                    .map(|(name, why)| {
                                        crate::ui::dir_text::says_line(format!("{name}: {why}"))
                                            .to_string()
                                    })
                                    .collect::<Vec<_>>()
                                    .join("\n"),
                            );
                        }
                    }
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }

    fn render_rows(
        &mut self,
        range: Range<usize>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let p = colors(cx);
        let users = self.users(cx);
        let mut rows = Vec::new();
        for (id, name) in range.filter_map(|ix| users.get(ix).cloned()) {
            let picked = self.picked.contains(&id);
            let url = user_avatar(self.state.read(cx), &id, None);
            let hover = p.hover;
            let uid = id.clone();
            rows.push(
                div()
                    .h(px(ROW_HEIGHT))
                    .w_full()
                    .child(
                        hrow()
                            .id(SharedString::from(format!("pick:{id}")))
                            .size_full()
                            .items_center()
                            .gap(px(12.))
                            .px(px(8.))
                            .rounded(px(10.))
                            .text_color(p.fg_primary)
                            .cursor_pointer()
                            // (lane features) picked: an accent border, no tick (Maher: no circled checks)
                            .border_1()
                            .border_color(if picked {
                                p.accent
                            } else {
                                gpui::transparent_black()
                            })
                            .when(!picked, move |d| d.hover(move |s| s.bg(hover)))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.toggle(&uid);
                                cx.notify();
                            }))
                            .child(
                                hrow()
                                    .flex_1()
                                    .min_w_0()
                                    .items_center()
                                    .gap(px(8.))
                                    .child(crate::ui::profile::worn::around(
                                        self.state.read(cx),
                                        &id,
                                        32.,
                                        "pick",
                                        avatar(url, 32., &p, None).into_any_element(),
                                        cx,
                                    ))
                                    .child(crate::ui::profile::name_style::name_in_look(
                                        name,
                                        crate::ui::profile::name_style::member_look(
                                            self.state.read(cx),
                                            None,
                                            &id,
                                        ),
                                        16.,
                                        24.,
                                        gpui::FontWeight::NORMAL,
                                        p.fg_primary,
                                    )),
                            ),
                    )
                    .into_any_element(),
            );
        }
        rows
    }
}

impl Render for AddMembers {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::ui::stream_privacy::private(
            crate::ui::stream_privacy::Private::Conversations,
            window,
        );
        let count = self.users(cx).len();
        let weak = cx.weak_entity();
        Frame::new("add-members")
            .title(t("Add friends to group").into_owned())
            .disabled(self.busy)
            .error(self.error.clone())
            .action(Action::cancel())
            .action(
                Action::new(t("Add").into_owned())
                    .disabled(self.picked.is_empty())
                    .loading(self.busy)
                    .on_click(move |window, cx| {
                        weak.update(cx, |this, cx| this.submit(window, cx)).ok();
                    }),
            )
            .child(
                frame::column()
                    .child(frame::text_field(window, cx, None, &self.search, None))
                    .child(
                        div().h(px(320.)).w_full().child(
                            uniform_list(
                                "add-members-list",
                                count,
                                cx.processor(|this, range, window, cx| {
                                    // rows' pictures in the app's bounded cache (image_cache.rs)
                                    let rows = this.render_rows(range, window, cx);
                                    crate::image_cache::held_rows(rows, cx)
                                }),
                            )
                            .size_full(),
                        ),
                    ),
            )
    }
}

// ------------------------------------------------- dev commands

/// Development command `modal <name> [args]` for the dialogs in this file;
/// false when the name is not one of them. `@` is the server on screen,
/// `.` the channel on screen.
pub fn dev_open(
    name: &str,
    args: &[&str],
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
) -> bool {
    let server = |i: usize, cx: &App| match args.get(i).copied() {
        Some("@") | None => state.read(cx).current_server().map(str::to_owned),
        Some(id) => Some(id.to_owned()),
    };
    let channel = |i: usize, cx: &App| match args.get(i).copied() {
        Some(".") | None => state.read(cx).current_channel(),
        Some(id) => Some(id.to_owned()),
    };
    let arg_at = |i: usize| args.get(i).map(|s| s.to_string());
    match name {
        "create-category" => {
            if let Some(s) = server(0, cx) {
                open_create_category(window, cx, state, &s);
            }
        }
        "delete-category" => {
            if let (Some(s), Some(c)) = (server(0, cx), arg_at(1)) {
                open_delete_category(window, cx, state, &s, &c, None);
            }
        }
        "channel-info" => {
            if let Some(c) = channel(0, cx) {
                open_channel_info(window, cx, state, &c);
            }
        }
        "channel-mature" => {
            if let Some(c) = channel(0, cx) {
                open_channel_toggle_mature(window, cx, state, &c);
            }
        }
        "create-role" => {
            if let Some(s) = server(0, cx) {
                open_create_role(window, cx, state, &s, |id, _, _| {
                    log::info!("created role {id}")
                });
            }
        }
        "delete-role" => {
            if let (Some(s), Some(r)) = (server(0, cx), arg_at(1)) {
                open_delete_role(window, cx, state, &s, &r, |_, _| {});
            }
        }
        "delete-emoji" => {
            if let Some(e) = arg_at(0) {
                open_delete_emoji(window, cx, state, &e);
            }
        }
        "edit-emoji" => {
            if let Some(e) = arg_at(0) {
                open_edit_emoji(window, cx, state, &e);
            }
        }
        "create-thread" => {
            if let Some(c) = channel(0, cx) {
                open_create_thread(window, cx, state, &c, arg_at(1), None);
            }
        }
        "add-members" => {
            if let Some(g) = channel(0, cx) {
                open_add_members(window, cx, state, &g);
            }
        }
        _ => return false,
    }
    true
}

/// (lane features) the server's reason in words; a type the app has no
/// words for keeps its name, so it is never only "Something went wrong"
fn reason(e: &zrzur_core::ApiError) -> String {
    let text = super::error_message(e);
    match e.kind() {
        Some(kind) if zrzur_core::errors::kind_key(&kind).is_none() && kind != "TeamConflict" => {
            format!("{text} ({kind})")
        }
        _ => text,
    }
}

//! Channel dialogs on the web's dialog frame (`frame.rs`, `Dialog.tsx`):
//! create (`CreateChannel.tsx`), delete / leave group / close DM
//! (`DeleteChannel.tsx`), a new group with friends (`CreateGroup.tsx`), and
//! the name and description editor (the overview of `ChannelSettings`,
//! which has no dialog of its own on the web).

use std::collections::BTreeSet;
use std::ops::Range;

use gpui::{
    AnyElement, App, AppContext, Context, Entity, FontWeight, Hsla, InteractiveElement,
    IntoElement, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled,
    Subscription, Window, div, prelude::FluentBuilder, px, uniform_list,
};
use gpui_component::{
    Icon, WindowExt as _,
    input::{InputEvent, InputState},
    v_flex,
};
use gpui_kit_assets::IconName as L;
use zrzur_core::models as v0;
use zrzur_i18n::{t, t_ctx};

use super::call;
use super::frame::{self, Action, ActionVariant, Frame, Size};
use super::kit;
use crate::state::{AppState, Route};
use crate::ui::avatar::user_avatar;
use crate::ui::settings::parts::{self, hrow};
use crate::ui::{arg, colors, tf};

/// The browser's `maxlength`: typing past the limit is cut off.
fn limit(input: &Entity<InputState>, max: usize, window: &mut Window, cx: &mut App) {
    let value = input.read(cx).value().to_string();
    if value.chars().count() > max {
        let cut: String = value.chars().take(max).collect();
        input.update(cx, |s, cx| s.set_value(cut, window, cx));
    }
}

/// `color-mix(in srgb, a t, b)`.
fn mix(a: Hsla, b: Hsla, t: f32) -> Hsla {
    let a: gpui::Rgba = a.into();
    let b: gpui::Rgba = b.into();
    gpui::Rgba {
        r: a.r * t + b.r * (1. - t),
        g: a.g * t + b.g * (1. - t),
        b: a.b * t + b.b * (1. - t),
        a: 1.,
    }
    .into()
}

// ---------------------------------------------------------- create channel

/// The channel types of the picker, in the web's order.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ChannelKind {
    Text,
    Voice,
    Stage,
    Announcement,
    Forum,
}

impl ChannelKind {
    fn icon(self) -> L {
        match self {
            ChannelKind::Text => L::Hash,
            ChannelKind::Voice => L::Volume2,
            ChannelKind::Stage => L::AudioWaveform,
            ChannelKind::Announcement => L::Megaphone,
            ChannelKind::Forum => L::NotebookPen,
        }
    }
    fn label(self) -> String {
        match self {
            ChannelKind::Text => t("Text").into_owned(),
            ChannelKind::Voice => t("Voice").into_owned(),
            ChannelKind::Stage => t_ctx("channel-type", "Stage").into_owned(),
            ChannelKind::Announcement => t("Announcement").into_owned(),
            ChannelKind::Forum => t("Forum").into_owned(),
        }
    }
    fn hint(self) -> String {
        match self {
            ChannelKind::Voice => t("Talk, video and screen sharing"),
            ChannelKind::Stage => t("Speakers talk, everyone else listens and can ask to speak."),
            ChannelKind::Announcement => {
                t("News and updates. Only moderators post, everyone reads.")
            }
            ChannelKind::Forum => {
                t("Posts with a title and tags; each post has its own conversation.")
            }
            ChannelKind::Text => t("Messages, images, GIFs and links"),
        }
        .into_owned()
    }
    fn placeholder(self) -> String {
        match self {
            ChannelKind::Voice => t("Voice channel").into_owned(),
            ChannelKind::Stage => t("Stage").into_owned(),
            _ => "new-channel".to_owned(),
        }
    }
    fn parse(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "text" => Some(ChannelKind::Text),
            "voice" => Some(ChannelKind::Voice),
            "stage" => Some(ChannelKind::Stage),
            "announcement" => Some(ChannelKind::Announcement),
            "forum" => Some(ChannelKind::Forum),
            _ => None,
        }
    }
}

const CHANNEL_NAME_MAX: usize = 32;
const CHANNEL_DESCRIPTION_MAX: usize = 1024;

/// "Create channel" in a server, optionally inside a category.
pub fn create_channel(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    server: &str,
    category: Option<String>,
) -> Entity<CreateChannel> {
    let view =
        cx.new(|cx| CreateChannel::new(state.clone(), server.to_owned(), category, window, cx));
    // `appearance="creation"` without a size: md (440)
    frame::open(window, cx, Size::Md, false, view.clone());
    view.read(cx)
        .name
        .clone()
        .update(cx, |s, cx| s.focus(window, cx));
    super::dev_view(cx, &view, CreateChannel::dev);
    view
}

/// Alias of [`create_channel`] in the lane's naming.
pub fn open_create_channel(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    server: &str,
    category: Option<String>,
) -> Entity<CreateChannel> {
    create_channel(window, cx, state, server, category)
}

pub struct CreateChannel {
    state: Entity<AppState>,
    server: String,
    category: Option<String>,
    kind: ChannelKind,
    private: bool,
    name: Entity<InputState>,
    description: Entity<InputState>,
    busy: bool,
    error: Option<String>,
    _subs: Vec<Subscription>,
}

impl CreateChannel {
    fn new(
        state: Entity<AppState>,
        server: String,
        category: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let kind = ChannelKind::Text;
        let name = cx.new(|cx| InputState::new(window, cx).placeholder(kind.placeholder()));
        let description = cx.new(|cx| {
            InputState::new(window, cx).placeholder(t("What this channel is for").into_owned())
        });
        let subs = vec![
            cx.subscribe_in(
                &name,
                window,
                |this: &mut Self, _, ev: &InputEvent, window, cx| match ev {
                    InputEvent::PressEnter { .. } => this.create(window, cx),
                    InputEvent::Change => {
                        limit(&this.name, CHANNEL_NAME_MAX, window, cx);
                        cx.notify()
                    }
                    _ => {}
                },
            ),
            cx.subscribe_in(
                &description,
                window,
                |this: &mut Self, _, ev: &InputEvent, window, cx| match ev {
                    InputEvent::PressEnter { .. } => this.create(window, cx),
                    InputEvent::Change => {
                        limit(&this.description, CHANNEL_DESCRIPTION_MAX, window, cx);
                        cx.notify()
                    }
                    _ => {}
                },
            ),
        ];
        Self {
            state,
            server,
            category,
            kind,
            private: false,
            name,
            description,
            busy: false,
            error: None,
            _subs: subs,
        }
    }

    /// Development commands: `type <name>`, `desc <text>`, `kind <text|voice|stage|announcement|forum>`,
    /// `voice` (the old toggle), `private`, `ok`.
    pub fn dev(&mut self, cmd: &str, arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            "type" => self
                .name
                .update(cx, |s, cx| s.set_value(arg.to_owned(), window, cx)),
            "desc" => self
                .description
                .update(cx, |s, cx| s.set_value(arg.to_owned(), window, cx)),
            "kind" => {
                if let Some(k) = ChannelKind::parse(arg) {
                    self.set_kind(k, window, cx)
                }
            }
            "voice" => self.set_kind(
                if self.kind == ChannelKind::Voice {
                    ChannelKind::Text
                } else {
                    ChannelKind::Voice
                },
                window,
                cx,
            ),
            "private" => self.private = !self.private,
            "ok" => self.create(window, cx),
            _ => {}
        }
        cx.notify();
    }

    fn set_kind(&mut self, kind: ChannelKind, window: &mut Window, cx: &mut Context<Self>) {
        self.kind = kind;
        let ph = kind.placeholder();
        self.name
            .update(cx, |s, cx| s.set_placeholder(ph, window, cx));
        cx.notify();
    }

    /// `Form2.canSubmit`: the name is required, 1–32 characters.
    fn can_submit(&self, cx: &App) -> bool {
        let n = self.name.read(cx).value().trim().chars().count();
        !self.busy && (1..=CHANNEL_NAME_MAX).contains(&n)
    }

    fn create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_submit(cx) {
            return;
        }
        let name = self.name.read(cx).value().trim().to_owned();
        let description = self.description.read(cx).value().trim().to_owned();
        let kind = self.kind;
        // one request: type, name, description, category and privacy
        let mut json = serde_json::json!({
            "type": match kind {
                ChannelKind::Voice | ChannelKind::Stage => "Voice",
                ChannelKind::Forum => "Forum",
                _ => "Text",
            },
            "name": name,
        });
        if !description.is_empty() {
            json["description"] = description.into();
        }
        // a stage is a voice room with speakers and an audience
        if kind == ChannelKind::Stage {
            json["voice"] = serde_json::json!({ "stage": true });
        }
        if kind == ChannelKind::Announcement {
            json["announcement"] = true.into();
        }
        if let Some(c) = self.category.as_ref().filter(|c| c.as_str() != "default") {
            json["category"] = c.clone().into();
        }
        if self.private {
            json["private"] = true.into();
        }
        let body: v0::DataCreateServerChannel = match serde_json::from_value(json) {
            Ok(b) => b,
            Err(e) => {
                self.error = Some(e.to_string());
                cx.notify();
                return;
            }
        };
        self.busy = true;
        self.error = None;
        cx.notify();
        let server = self.server.clone();
        call(
            &self.state,
            window,
            cx,
            move |api| async move { api.create_channel(&server, &body).await },
            |this: &mut Self, r, window, cx| {
                this.busy = false;
                match r {
                    Ok(channel) => {
                        let id = channel.id().to_owned();
                        let server = this.server.clone();
                        this.state.update(cx, |s, cx| {
                            s.apply_event(zrzur_core::types::EventV1::ChannelCreate(channel), cx);
                            s.navigate(
                                Route::Channel {
                                    server,
                                    channel: id,
                                },
                                cx,
                            );
                        });
                        window.close_dialog(cx);
                    }
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }

    /// One `Radio2.Option` of the type picker: 48 high, 14 inline padding,
    /// gap 10, radius 12 on the field colours; the chosen one has the accent
    /// border, a 6% accent tint and a check at its end.
    fn kind_option(&self, kind: ChannelKind, cx: &mut Context<Self>) -> AnyElement {
        let p = colors(cx);
        let checked = self.kind == kind;
        let disabled = self.busy;
        let hover_border = parts::field_border_hover();
        let hover_fg = p.fg_primary;
        let icon_color = if checked {
            p.accent_text
        } else {
            parts::icon_muted()
        };
        hrow()
            .id(SharedString::from(format!("channel-kind-{kind:?}")))
            .relative()
            .w_full()
            .min_w_0()
            .h(px(48.))
            .px(px(14.))
            .gap(px(10.))
            .items_center()
            .rounded(px(12.))
            .border_1()
            .border_color(if checked {
                p.accent
            } else {
                parts::field_border()
            })
            .bg(if checked {
                mix(p.accent, p.field, 0.06)
            } else {
                p.field
            })
            .text_color(if checked {
                p.fg_primary
            } else {
                p.fg_secondary
            })
            .when(disabled, |d| d.opacity(0.5))
            .when(!disabled, |d| {
                d.cursor_pointer()
                    .when(!checked, move |d| {
                        d.hover(move |s| s.border_color(hover_border).text_color(hover_fg))
                    })
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.set_kind(kind, window, cx)),
                    )
            })
            .child(
                hrow()
                    .min_w_0()
                    .items_center()
                    .gap(px(10.))
                    .child(Icon::new(kind.icon()).size(px(18.)).text_color(icon_color))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(kind.label()),
                    ),
            )
            .child(div().flex_1())
            .child(
                div()
                    .flex_none()
                    .size(px(18.))
                    .rounded_full()
                    .flex()
                    .items_center()
                    // (lane sweep) Maher's rule: the accent border marks the
                    // chosen kind; no circled check
                    .justify_center(),
            )
            .into_any_element()
    }
}

impl Render for CreateChannel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let description = {
            let s = self.state.read(cx);
            self.category
                .as_ref()
                .and_then(|c| {
                    s.store
                        .servers
                        .get(&self.server)?
                        .categories
                        .as_ref()?
                        .iter()
                        .find(|cat| &cat.id == c)
                        .map(|cat| cat.title.clone())
                })
                .unwrap_or_else(|| t("Channels are where your community talks.").into_owned())
        };
        let forums = !self
            .state
            .read(cx)
            .store
            .servers
            .get(&self.server)
            .map(|s| s.forums_disabled)
            .unwrap_or(false);
        let mut kinds = vec![
            ChannelKind::Text,
            ChannelKind::Voice,
            ChannelKind::Stage,
            ChannelKind::Announcement,
        ];
        if forums {
            kinds.push(ChannelKind::Forum);
        }
        // `grid-template-columns: 1fr 1fr`, gap 8
        let mut grid = v_flex().w_full().gap(px(8.));
        for pair in kinds.chunks(2) {
            let mut line = hrow().w_full().gap(px(8.));
            // equal cells: a cell's padding must not count toward its share
            for k in pair {
                line = line.child(div().flex_1().flex_basis(px(0.)).min_w_0().child(self.kind_option(*k, cx)));
            }
            if pair.len() == 1 {
                line = line.child(div().flex_1().flex_basis(px(0.)).min_w_0());
            }
            grid = grid.child(line);
        }
        let voice_like = matches!(self.kind, ChannelKind::Voice | ChannelKind::Stage);
        let mut name_field = kit::field("channel-name", &self.name)
            .label(t("Channel name").into_owned())
            .counter(CHANNEL_NAME_MAX)
            .disabled(self.busy);
        if !voice_like {
            name_field = name_field.prefix("#");
        }
        let weak = cx.weak_entity();
        let toggle_weak = cx.weak_entity();
        let private = self.private;
        Frame::new("create-channel")
            .title(t("Create channel").into_owned())
            .description(description)
            .show_close(false)
            .creation()
            .disabled(self.busy)
            .error(self.error.clone())
            .action(Action::cancel().variant(ActionVariant::Text))
            .action(
                Action::new(t("Create channel").into_owned())
                    .disabled(!self.can_submit(cx))
                    .loading(self.busy)
                    .on_click(move |window, cx| {
                        weak.update(cx, |this, cx| this.create(window, cx)).ok();
                    }),
            )
            .child(
                // `Column gap="lg"` (15)
                v_flex()
                    .w_full()
                    .gap(px(15.))
                    .child(
                        // TypePicker: legend, the options, the hint
                        v_flex()
                            .w_full()
                            .gap(px(8.))
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .line_height(px(16.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.fg_muted)
                                    .when(crate::ui::is_rtl(), |d| d.text_right())
                                    .child(t("Type").into_owned()),
                            )
                            .child(grid)
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .line_height(px(18.))
                                    .text_color(p.fg_muted)
                                    .when(crate::ui::is_rtl(), |d| d.text_right())
                                    .child(self.kind.hint()),
                            ),
                    )
                    .child(name_field.render(window, cx))
                    .child(
                        kit::field("channel-description", &self.description)
                            .label(t("Description (optional)").into_owned())
                            .disabled(self.busy)
                            .render(window, cx),
                    )
                    .child(
                        // PrivateWell: one boxed row on the field colours
                        div()
                            .w_full()
                            .rounded(px(12.))
                            .border_1()
                            .border_color(parts::field_border())
                            .bg(p.field)
                            .child(
                                parts::row("channel-private", t("Private channel").into_owned())
                                    .icon(L::Lock)
                                    .description(
                                        t("Only you and the roles or members you add can see it.")
                                            .into_owned(),
                                    )
                                    .control(parts::toggle(
                                        &p,
                                        "channel-private-toggle",
                                        private,
                                        move |v, _, cx| {
                                            toggle_weak
                                                .update(cx, |this, cx| {
                                                    this.private = v;
                                                    cx.notify();
                                                })
                                                .ok();
                                        },
                                    )),
                            ),
                    ),
            )
    }
}

// ------------------------------------------------------------ edit channel

/// "Channel settings": name and description (no web dialog of its own; the
/// overview of the channel settings, in the dialog frame).
pub fn edit_channel(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    channel: &str,
) -> Option<Entity<EditChannel>> {
    let Some(v0::Channel::TextChannel {
        name, description, ..
    }) = state.read(cx).store.channels.get(channel).cloned()
    else {
        return None;
    };
    let channel = channel.to_owned();
    let view = cx.new(|cx| {
        let n = cx.new(|cx| InputState::new(window, cx).default_value(name.clone()));
        let d = cx.new(|cx| {
            InputState::new(window, cx).default_value(description.clone().unwrap_or_default())
        });
        let subs = vec![
            cx.subscribe_in(
                &n,
                window,
                |this: &mut EditChannel, _, ev: &InputEvent, window, cx| match ev {
                    InputEvent::PressEnter { .. } => this.save(window, cx),
                    InputEvent::Change => {
                        limit(&this.name, CHANNEL_NAME_MAX, window, cx);
                        cx.notify()
                    }
                    _ => {}
                },
            ),
            cx.subscribe_in(
                &d,
                window,
                |this: &mut EditChannel, _, ev: &InputEvent, window, cx| {
                    if let InputEvent::Change = ev {
                        limit(&this.description, CHANNEL_DESCRIPTION_MAX, window, cx);
                        cx.notify()
                    }
                },
            ),
        ];
        EditChannel {
            state: state.clone(),
            channel,
            name: n,
            description: d,
            busy: false,
            error: None,
            _subs: subs,
        }
    });
    frame::open(window, cx, Size::Md, false, view.clone());
    super::dev_view(cx, &view, EditChannel::dev);
    Some(view)
}

/// Alias of [`edit_channel`] in the lane's naming.
pub fn open_edit_channel(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    channel: &str,
) -> Option<Entity<EditChannel>> {
    edit_channel(window, cx, state, channel)
}

pub struct EditChannel {
    state: Entity<AppState>,
    channel: String,
    name: Entity<InputState>,
    description: Entity<InputState>,
    busy: bool,
    error: Option<String>,
    _subs: Vec<Subscription>,
}

impl EditChannel {
    /// Development commands: `type <name>`, `desc <text>`, `ok`.
    pub fn dev(&mut self, cmd: &str, arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            "type" => self
                .name
                .update(cx, |s, cx| s.set_value(arg.to_owned(), window, cx)),
            "desc" => self
                .description
                .update(cx, |s, cx| s.set_value(arg.to_owned(), window, cx)),
            "ok" => self.save(window, cx),
            _ => {}
        }
        cx.notify();
    }

    fn can_save(&self, cx: &App) -> bool {
        let n = self.name.read(cx).value().trim().chars().count();
        !self.busy && (1..=CHANNEL_NAME_MAX).contains(&n)
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_save(cx) {
            return;
        }
        let name = self.name.read(cx).value().trim().to_owned();
        let description = self.description.read(cx).value().trim().to_owned();
        let json = if description.is_empty() {
            serde_json::json!({ "name": name, "remove": ["Description"] })
        } else {
            serde_json::json!({ "name": name, "description": description })
        };
        let Ok(body) = serde_json::from_value::<v0::DataEditChannel>(json) else {
            return;
        };
        self.busy = true;
        self.error = None;
        cx.notify();
        let id = self.channel.clone();
        call(
            &self.state,
            window,
            cx,
            move |api| async move { api.edit_channel(&id, &body).await },
            |this: &mut Self, r, window, cx| {
                this.busy = false;
                match r {
                    Ok(channel) => {
                        this.state.update(cx, |s, cx| s.upsert_channel(channel, cx));
                        window.close_dialog(cx);
                    }
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }
}

impl Render for EditChannel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let weak = cx.weak_entity();
        Frame::new("edit-channel")
            .title(t("Channel settings").into_owned())
            .disabled(self.busy)
            .error(self.error.clone())
            .action(Action::cancel())
            .action(
                Action::new(t("Save").into_owned())
                    .disabled(!self.can_save(cx))
                    .loading(self.busy)
                    .on_click(move |window, cx| {
                        weak.update(cx, |this, cx| this.save(window, cx)).ok();
                    }),
            )
            .child(
                v_flex()
                    .w_full()
                    .gap(px(15.))
                    .child(
                        kit::field("edit-channel-name", &self.name)
                            .label(t("Channel name").into_owned())
                            .counter(CHANNEL_NAME_MAX)
                            .disabled(self.busy)
                            .render(window, cx),
                    )
                    .child(
                        kit::field("edit-channel-description", &self.description)
                            .label(t("Channel description").into_owned())
                            .disabled(self.busy)
                            .render(window, cx),
                    ),
            )
    }
}

// ---------------------------------------------------------- delete channel

/// "Delete …?" for a server channel, "Leave …?" for a group and "Close
/// conversation with …?" for a DM (one endpoint for all three; a closed
/// ticket goes through the tickets route, as its staff delete it too).
pub fn delete_channel(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    channel: &str,
) -> Option<Entity<DeleteChannel>> {
    let s = state.read(cx);
    let voice = crate::ui::voice_channel::is_voice(s, channel);
    let (kind, name, title, text, button, ticket_server) = match s.store.channels.get(channel) {
        Some(v0::Channel::TextChannel {
            name,
            server,
            ticket,
            ..
        }) => (
            Kind::Delete,
            name.clone(),
            tf("Delete {0}?", &[arg(crate::ui::pages::applications::isolate(&name))]),
            t("Once it's deleted, there's no going back."),
            t("Delete"),
            ticket
                .as_ref()
                .filter(|tk| tk.closed)
                .map(|_| server.clone()),
        ),
        Some(v0::Channel::Group { name, .. }) => (
            Kind::Leave,
            name.clone(),
            tf("Leave {0}?", &[arg(crate::ui::pages::applications::isolate(&name))]),
            t("You won't be able to rejoin unless you are re-invited."),
            t("Leave"),
            None,
        ),
        Some(c @ v0::Channel::DirectMessage { .. }) => {
            let partner = s
                .store
                .dm_partner(c)
                .map(|u| s.store.display_name(&u.id, None))
                .unwrap_or_default();
            (
                Kind::Close,
                partner.clone(),
                tf("Close conversation with {0}?", &[arg(partner)]),
                t("You can re-open it later, but it will disappear on both sides."),
                t("Close"),
                None,
            )
        }
        _ => return None,
    };
    let (text, button) = (text.into_owned(), button.into_owned());
    let view = cx.new(|_| DeleteChannel {
        state: state.clone(),
        channel: channel.to_owned(),
        kind,
        name,
        voice,
        ticket_server,
        title,
        text,
        button,
        busy: false,
        error: None,
    });
    frame::open(window, cx, Size::Sm, false, view.clone());
    super::dev_view(cx, &view, DeleteChannel::dev);
    Some(view)
}

/// Alias of [`delete_channel`] in the lane's naming.
pub fn open_delete_channel(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    channel: &str,
) -> Option<Entity<DeleteChannel>> {
    delete_channel(window, cx, state, channel)
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Delete,
    Leave,
    Close,
}

pub struct DeleteChannel {
    state: Entity<AppState>,
    channel: String,
    kind: Kind,
    name: String,
    voice: bool,
    /// the server of a closed ticket (deleted through the tickets route)
    ticket_server: Option<String>,
    title: String,
    text: String,
    button: String,
    busy: bool,
    error: Option<String>,
}

impl DeleteChannel {
    /// Development commands: `ok`.
    pub fn dev(&mut self, cmd: &str, _arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        if cmd == "ok" {
            self.confirm(window, cx);
        }
    }

    fn confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.error = None;
        cx.notify();
        let id = self.channel.clone();
        let ticket_server = self.ticket_server.clone();
        call(
            &self.state,
            window,
            cx,
            move |api| async move {
                match ticket_server {
                    Some(server) => api.delete_server_ticket(&server, &id).await,
                    None => api.delete_channel(&id, false).await,
                }
            },
            |this: &mut Self, r, window, cx| {
                this.busy = false;
                match r {
                    Ok(()) => {
                        let id = this.channel.clone();
                        this.state.update(cx, |s, cx| s.forget_channel(&id, cx));
                        window.close_dialog(cx);
                    }
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }
}

impl Render for DeleteChannel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let weak = cx.weak_entity();
        let mut confirm = Action::new(self.button.clone())
            .variant(ActionVariant::Destructive)
            .loading(self.busy)
            .on_click(move |window, cx| {
                weak.update(cx, |this, cx| this.confirm(window, cx)).ok();
            });
        match self.kind {
            Kind::Delete => confirm = confirm.icon(L::Trash),
            Kind::Leave => confirm = confirm.icon(L::LogOut),
            Kind::Close => {}
        }
        Frame::new("delete-channel")
            .title(self.title.clone())
            .description(self.text.clone())
            .danger()
            .disabled(self.busy)
            .error(self.error.clone())
            .action(Action::cancel())
            .action(confirm)
            .when(self.kind == Kind::Delete, |f| {
                f.child(frame::subject(
                    &p,
                    Icon::new(if self.voice { L::Volume2 } else { L::Hash }).size(px(20.)),
                    self.name.clone(),
                    Some(t("The channel and all of its messages").into_owned().into()),
                ))
            })
    }
}

// ------------------------------------------------------------ create group

/// "Create a new group" with friends.
pub fn create_group(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
) -> Entity<CreateGroup> {
    let view = cx.new(|cx| {
        let name = cx.new(|cx| InputState::new(window, cx));
        let search = cx.new(|cx| {
            InputState::new(window, cx).placeholder(t("Search for users...").into_owned())
        });
        let subs = vec![
            cx.subscribe_in(
                &name,
                window,
                |this: &mut CreateGroup, _, ev: &InputEvent, window, cx| match ev {
                    InputEvent::PressEnter { .. } => this.create(window, cx),
                    InputEvent::Change => {
                        limit(&this.name, GROUP_NAME_MAX, window, cx);
                        cx.notify()
                    }
                    _ => {}
                },
            ),
            cx.subscribe_in(
                &search,
                window,
                |_: &mut CreateGroup, _, ev: &InputEvent, _, cx| {
                    if let InputEvent::Change = ev {
                        cx.notify();
                    }
                },
            ),
        ];
        CreateGroup {
            state: state.clone(),
            name,
            search,
            picked: BTreeSet::new(),
            busy: false,
            error: None,
            _subs: subs,
        }
    });
    // `minWidth={420}` inside the creation default md (440)
    frame::open(window, cx, Size::Md, false, view.clone());
    view.read(cx)
        .name
        .clone()
        .update(cx, |s, cx| s.focus(window, cx));
    super::dev_view(cx, &view, CreateGroup::dev);
    view
}

/// Alias of [`create_group`] in the lane's naming.
pub fn open_create_group(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
) -> Entity<CreateGroup> {
    create_group(window, cx, state)
}

const GROUP_NAME_MAX: usize = 32;
const ROW_HEIGHT: f32 = 48.;

pub struct CreateGroup {
    state: Entity<AppState>,
    name: Entity<InputState>,
    search: Entity<InputState>,
    picked: BTreeSet<String>,
    busy: bool,
    error: Option<String>,
    _subs: Vec<Subscription>,
}

impl CreateGroup {
    /// Development commands: `type <name>`, `search <text>`, `pick <user>`, `ok`.
    pub fn dev(&mut self, cmd: &str, arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            "type" => self
                .name
                .update(cx, |s, cx| s.set_value(arg.to_owned(), window, cx)),
            "search" => self
                .search
                .update(cx, |s, cx| s.set_value(arg.to_owned(), window, cx)),
            "pick" => self.toggle(arg),
            "ok" => self.create(window, cx),
            _ => {}
        }
        cx.notify();
    }

    fn toggle(&mut self, user: &str) {
        if !self.picked.remove(user) {
            self.picked.insert(user.to_owned());
        }
    }

    fn can_submit(&self, cx: &App) -> bool {
        let n = self.name.read(cx).value().trim().chars().count();
        !self.busy && (1..=GROUP_NAME_MAX).contains(&n)
    }

    /// Friends matching the search (Arabic-folded), by name.
    fn users(&self, cx: &App) -> Vec<(String, String)> {
        use zrzur_logic::common::arabic_fold::{any_text_matches, compare_names};
        let s = self.state.read(cx);
        let query = self.search.read(cx).value().to_string();
        let mut out: Vec<(String, String)> = s
            .store
            .friends()
            .into_iter()
            .map(|u| {
                (
                    u.id.clone(),
                    s.store.display_name(&u.id, None),
                    u.username.clone(),
                )
            })
            .filter(|(_, name, username)| {
                any_text_matches(&[Some(name.as_str()), Some(username.as_str())], &query)
            })
            .map(|(id, name, _)| (id, name))
            .collect();
        out.sort_by(|a, b| compare_names(&a.1, &b.1));
        out
    }

    pub fn create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_submit(cx) {
            return;
        }
        let name = self.name.read(cx).value().trim().to_owned();
        let Ok(body) = serde_json::from_value::<v0::DataCreateGroup>(serde_json::json!({
            "name": name,
            "users": self.picked.iter().collect::<Vec<_>>(),
        })) else {
            return;
        };
        self.busy = true;
        self.error = None;
        cx.notify();
        call(
            &self.state,
            window,
            cx,
            move |api| async move { api.create_group(&body).await },
            |this: &mut Self, r, window, cx| {
                this.busy = false;
                match r {
                    Ok(channel) => {
                        this.state.update(cx, |s, cx| s.upsert_channel(channel, cx));
                        window.close_dialog(cx);
                    }
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }

    /// `Form2.VirtualSelect multiple`: the whole row picks the person (48
    /// high), the avatar (32) and the name 8 apart, a round tick at the end.
    fn render_rows(
        &mut self,
        range: Range<usize>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let p = colors(cx);
        let users = self.users(cx);
        // `--z-border-strong`
        let tick_border = parts::rgba(160, 170, 255, 0.24);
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
                            .id(SharedString::from(format!("group-pick:{id}")))
                            .size_full()
                            .items_center()
                            .gap(px(12.))
                            .px(px(8.))
                            .rounded(px(10.))
                            .text_color(p.fg_primary)
                            .cursor_pointer()
                            .when(picked, |d| d.bg(p.accent.opacity(0.14)))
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
                                    .child(crate::ui::kit::avatar::Avatar::new(
                                        url,
                                        name.clone(),
                                        32.,
                                    ))
                                    .child(div().min_w_0().truncate().child(name)),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .size(px(20.))
                                    .rounded_full()
                                    .border(px(1.5))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .border_color(if picked { p.accent } else { tick_border })
                                    .when(picked, |d| {
                                        d.bg(p.accent).child(
                                            Icon::new(L::Check)
                                                .size(px(12.))
                                                .text_color(p.accent_text),
                                        )
                                    }),
                            ),
                    )
                    .into_any_element(),
            );
        }
        rows
    }
}

impl Render for CreateGroup {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let count = self.users(cx).len();
        let picked = self.picked.len();
        let weak = cx.weak_entity();
        // `Text class="label"` (12/16, 500)
        let label = |s: String| {
            div()
                .text_size(px(12.))
                .line_height(px(16.))
                .font_weight(FontWeight::MEDIUM)
                .child(s)
        };
        Frame::new("create-group")
            .title(t("Create a new group").into_owned())
            .show_close(false)
            .creation()
            .disabled(self.busy)
            .error(self.error.clone())
            .action(Action::cancel().variant(ActionVariant::Text))
            .action(
                Action::new(t("Create").into_owned())
                    .disabled(!self.can_submit(cx))
                    .on_click(move |window, cx| {
                        weak.update(cx, |this, cx| this.create(window, cx)).ok();
                    }),
            )
            .child(
                frame::column()
                    .child(
                        kit::field("group-name", &self.name)
                            .label(t("Group name").into_owned())
                            .counter(GROUP_NAME_MAX)
                            .disabled(self.busy)
                            .render(window, cx),
                    )
                    .child(
                        hrow()
                            .w_full()
                            .items_center()
                            .justify_between()
                            .gap(px(8.))
                            .child(label(t("Select members to add").into_owned()))
                            .when(picked > 0, |d| {
                                d.child(label(tf(
                                    "{0, plural, one {# selected} other {# selected}}",
                                    &[picked.into()],
                                )))
                            }),
                    )
                    .child(frame::text_field(window, cx, None, &self.search, None))
                    .child(
                        div().h(px(320.)).w_full().child(
                            uniform_list(
                                "create-group-list",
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

// ------------------------------------------------------ invite card preview

/// The invite card of `ui/invite_card.rs` alone in a dialog (development:
/// `modal invite-card <code>`; `dlg join` presses its button).
pub struct InviteCardPreview {
    state: Entity<AppState>,
    code: String,
}

impl InviteCardPreview {
    pub fn dev(&mut self, cmd: &str, _arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            "join" => crate::ui::invite_card::join(&self.state, &self.code, window, cx),
            "reload" => crate::ui::invite_card::forget(&self.code, cx),
            _ => {}
        }
        cx.notify();
    }
}

impl Render for InviteCardPreview {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        Frame::new("invite-card-preview").child(crate::ui::invite_card::render(
            &self.state,
            &self.code,
            window,
            cx,
        ))
    }
}

/// Development command `modal <name> [args]` for the dialogs in this file;
/// false when the name is not one of them. (`create-channel`,
/// `edit-channel`, `delete-channel` and `create-group` are named in
/// `shell.rs` itself.)
pub fn dev_open(
    name: &str,
    args: &[&str],
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
) -> bool {
    match name {
        "invite-card" => {
            let Some(code) = args.first().and_then(|a| super::parse_invite_code(a)) else {
                return true;
            };
            let view = cx.new(|_| InviteCardPreview {
                state: state.clone(),
                code,
            });
            frame::open(window, cx, Size::Px(480), false, view.clone());
            super::dev_view(cx, &view, InviteCardPreview::dev);
            true
        }
        _ => false,
    }
}

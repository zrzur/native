//! Server dialogs, on the shared dialog frame (`frame.rs`):
//!
//! | web (`components/modal/…`)                         | here                            |
//! |----------------------------------------------------|---------------------------------|
//! | `lib/CreateServerFlow.tsx` (own-server step), `modals/CreateServer.tsx`, `CreateOrJoinServer.tsx` | [`add_server`] / [`open_create_server`] |
//! | `modals/CreateGroupOrServer.tsx`                   | [`open_create_group_or_server`] |
//! | `modals/JoinServer.tsx`                            | [`join_server`]                 |
//! | `modals/Invite.tsx`                                | [`invite_preview`], [`open_preview`] |
//! | `modals/CreateInvite.tsx` (+ `inviteOptions.ts`)   | [`create_invite`]               |
//! | `modals/LeaveServer.tsx`                           | [`leave_server`]                |

#[allow(unused_imports)]
use crate::ui::kit::select::{SelectItem, SelectMenu}; // (lane controls) the app's one select
use gpui::{
    App, AppContext, Context, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    Render, SharedString, StatefulInteractiveElement, Styled, StyledImage, Subscription, Window,
    div, prelude::FluentBuilder, px,
};
use gpui_component::{
    Icon,
    input::{Input, InputEvent, InputState},
    v_flex,
};
use gpui_kit_assets::IconName as L;
use zrzur_core::models as v0;
use zrzur_i18n::{t, t_args};

use super::event_parts;
use super::frame::{self, Action, ActionVariant, Frame, Size};
use super::{call, copy, invite_link, kit, parse_invite_code, plain};
use crate::state::AppState;
use crate::ui::avatar::{file_url, initials};
use crate::ui::settings::parts::{self, hrow};
use crate::ui::{arg, colors, is_rtl, tf};

/// `--z-live`
fn live() -> gpui::Hsla {
    crate::ui::frame::tok::current().status_success
}

/// The web's `Avatar` with a fallback: a picture, else the name's initials
/// on the accent, round.
fn fallback_avatar(url: Option<String>, name: &str, size: f32, cx: &App) -> gpui::AnyElement {
    let p = colors(cx);
    match url {
        Some(url) => gpui::img(SharedString::from(url))
            .size(px(size))
            .flex_none()
            .rounded_full()
            .object_fit(gpui::ObjectFit::Cover)
            .into_any_element(),
        None => div()
            .size(px(size))
            .flex_none()
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(p.accent)
            .text_color(gpui::white())
            .text_size(px(size * 0.4))
            .font_weight(FontWeight::SEMIBOLD)
            .child(crate::ui::dir_text::auto_line(initials(name)))
            .into_any_element(),
    }
}

// ------------------------------------------------------------- add server

/// The web's `create_server` / `create_or_join_server` dialogs (both open
/// `CreateServerFlow`). Its template and import steps are `lib/*` of the
/// frame lane; this is the flow's own-server step.
pub fn open_create_server(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
) -> Entity<super::server_flow::CreateServerFlow> {
    add_server(window, cx, state)
}

/// "Make your server": the whole flow (pick a start, who it is for, make it
/// yours; lane pagesx, `server_flow.rs`).
pub fn add_server(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
) -> Entity<super::server_flow::CreateServerFlow> {
    super::server_flow::open(window, cx, state)
}

/// The own-server step alone (before the flow was ported).
#[allow(dead_code)]
pub fn add_server_own(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
) -> Entity<AddServer> {
    let view = cx.new(|cx| AddServer::new(state.clone(), window, cx));
    frame::open(window, cx, frame::CARD, false, view.clone());
    view.read(cx)
        .name
        .clone()
        .update(cx, |s, cx| s.focus(window, cx));
    super::dev_view(cx, &view, AddServer::dev);
    view
}

pub struct AddServer {
    state: Entity<AppState>,
    name: Entity<InputState>,
    agreed: bool,
    busy: bool,
    error: Option<String>,
    _subs: Vec<Subscription>,
}

/// Cuts a name to the server name limit without splitting a character.
fn clip(s: &str, limit: usize) -> String {
    s.chars().take(limit).collect()
}

const NAME_LIMIT: usize = 32;

impl AddServer {
    fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let me = {
            let s = state.read(cx);
            s.store
                .me
                .clone()
                .map(|id| crate::ui::people::name_in(&s.store, &id, None))
                .unwrap_or_default()
        };
        let empty = t_args("{name}'s server", &[("name", "".into())]);
        let room = NAME_LIMIT.saturating_sub(empty.chars().count());
        let default = t_args(
            "{name}'s server",
            &[("name", clip(&me, room).trim().to_owned().into())],
        )
        .trim()
        .to_owned();
        let name = cx.new(|cx| InputState::new(window, cx).default_value(default));
        let subs = vec![cx.subscribe_in(
            &name,
            window,
            |this: &mut Self, _, ev: &InputEvent, window, cx| match ev {
                InputEvent::PressEnter { .. } => this.create(window, cx),
                InputEvent::Change => cx.notify(),
                _ => {}
            },
        )];
        Self {
            state,
            name,
            agreed: false,
            busy: false,
            error: None,
            _subs: subs,
        }
    }

    /// Development commands: `type <name>`, `check`, `ok`.
    pub fn dev(&mut self, cmd: &str, arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            "type" => self
                .name
                .update(cx, |s, cx| s.set_value(arg.to_owned(), window, cx)),
            "check" => self.agreed = !self.agreed,
            "ok" => self.create(window, cx),
            _ => {}
        }
        cx.notify();
    }

    fn typed(&self, cx: &App) -> String {
        self.name.read(cx).value().trim().to_owned()
    }

    fn can_create(&self, cx: &App) -> bool {
        let n = self.typed(cx);
        !self.busy && self.agreed && !n.is_empty() && n.chars().count() <= NAME_LIMIT
    }

    fn create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_create(cx) {
            return;
        }
        let body: v0::DataCreateServer =
            match serde_json::from_value(serde_json::json!({ "name": self.typed(cx) })) {
                Ok(b) => b,
                Err(_) => return,
            };
        self.busy = true;
        self.error = None;
        cx.notify();
        call(
            &self.state,
            window,
            cx,
            move |api| async move { api.create_server(&body).await },
            |this: &mut Self, r, window, cx| {
                this.busy = false;
                match r {
                    Ok(created) => {
                        this.state.update(cx, |s, cx| {
                            s.joined_server(created.server, created.channels, cx)
                        });
                        frame::close(window, cx);
                    }
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }
}

impl Render for AddServer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let can = self.can_create(cx);
        let weak = cx.entity().downgrade();
        let state = self.state.clone();
        let w1 = weak.clone();
        let busy = self.busy;
        Frame::new("add-server")
            .title(t("Make your server").into_owned())
            .creation()
            .disabled(busy)
            .error(self.error.clone())
            .action(Action::cancel())
            .action(
                Action::new(
                    if busy {
                        t("Setting up…")
                    } else {
                        t("Create")
                    }
                    .into_owned(),
                )
                .loading(busy)
                .disabled(!can)
                .on_click(move |window, cx| {
                    w1.update(cx, |v, cx| v.create(window, cx)).ok();
                }),
            )
            .child(
                frame::column()
                    .gap(px(12.))
                    .child(frame::text_field(
                        window,
                        cx,
                        Some(t("Server name").into_owned().into()),
                        &self.name,
                        Some(NAME_LIMIT),
                    ))
                    .child(kit::checkbox(
                        "server-rules",
                        self.agreed,
                        busy,
                        plain(&t("I agree to <0>Zrzur's rules for server owners</0>")),
                        cx,
                        move |v, _, cx| {
                            weak.update(cx, |this, cx| {
                                this.agreed = v;
                                cx.notify();
                            })
                            .ok();
                        },
                    ))
                    .child(
                        hrow()
                            .w_full()
                            .gap(px(8.))
                            .pt(px(12.))
                            .items_center()
                            .flex_wrap()
                            .border_t_1()
                            .border_color(parts::border_subtle())
                            .child(
                                div()
                                    .text_size(px(14.))
                                    .text_color(p.fg_muted)
                                    .child(t("Got an invite?").into_owned()),
                            )
                            .child(
                                parts::button(
                                    &p,
                                    "join-instead",
                                    t("Join with an invite").into_owned(),
                                    parts::Variant::Text,
                                )
                                .when(!busy, |b| {
                                    b.on_click(move |_, window, cx| {
                                        frame::close(window, cx);
                                        join_server(window, cx, &state);
                                    })
                                }),
                            ),
                    ),
            )
    }
}

// ------------------------------------------------- create group or server

/// "Create a group or server" (`CreateGroupOrServer.tsx`).
pub fn open_create_group_or_server(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
) -> Entity<CreateGroupOrServer> {
    let view = cx.new(|_| CreateGroupOrServer {
        state: state.clone(),
        server: true,
    });
    frame::open(window, cx, frame::CARD, false, view.clone());
    view
}

pub struct CreateGroupOrServer {
    state: Entity<AppState>,
    /// a server is chosen, else a group
    server: bool,
}

impl Render for CreateGroupOrServer {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let weak = cx.entity().downgrade();
        let pick = |server: bool| {
            let w = weak.clone();
            move |_: &mut Window, cx: &mut App| {
                let _ = w.update(cx, |v, cx| {
                    v.server = server;
                    cx.notify();
                });
            }
        };
        let (state, server) = (self.state.clone(), self.server);
        Frame::new("create-group-or-server")
            .title(t("Create a group or server").into_owned())
            .description(t("Would you like to create a new group or server?").into_owned())
            .creation()
            .action(Action::cancel())
            .action(
                Action::new(t("Next").into_owned()).on_click(move |window, cx| {
                    frame::close(window, cx);
                    if server {
                        add_server(window, cx, &state);
                    } else {
                        super::create_group(window, cx, &state);
                    }
                }),
            )
            .child(
                v_flex()
                    .w_full()
                    .gap(px(8.))
                    .child(event_parts::choice(
                        &p,
                        "create-server",
                        L::House,
                        t("Server").into_owned(),
                        t("A home for your community, with channels and roles.").into_owned(),
                        server,
                        pick(true),
                    ))
                    .child(event_parts::choice(
                        &p,
                        "create-group",
                        L::Users,
                        t("Group").into_owned(),
                        t("One private chat for a few friends.").into_owned(),
                        !server,
                        pick(false),
                    )),
            )
    }
}

// ------------------------------------------------------------ join server

/// "Join a server": a code or invite link, then the invite preview.
pub fn join_server(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
) -> Entity<JoinServer> {
    let view = cx.new(|cx| JoinServer::new(state.clone(), window, cx));
    frame::open(window, cx, frame::CARD, false, view.clone());
    view.read(cx)
        .link
        .clone()
        .update(cx, |s, cx| s.focus(window, cx));
    super::dev_view(cx, &view, JoinServer::dev);
    view
}

pub struct JoinServer {
    state: Entity<AppState>,
    link: Entity<InputState>,
    pending: bool,
    error: Option<String>,
    _subs: Vec<Subscription>,
}

impl JoinServer {
    fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let link = cx.new(|cx| InputState::new(window, cx).placeholder("invite/abc123"));
        let subs = vec![cx.subscribe_in(
            &link,
            window,
            |this: &mut Self, _, ev: &InputEvent, window, cx| match ev {
                InputEvent::PressEnter { .. } => this.submit(window, cx),
                InputEvent::Change => cx.notify(),
                _ => {}
            },
        )];
        Self {
            state,
            link,
            pending: false,
            error: None,
            _subs: subs,
        }
    }

    /// Development commands: `type <link>`, `ok`.
    pub fn dev(&mut self, cmd: &str, arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            "type" => self
                .link
                .update(cx, |s, cx| s.set_value(arg.to_owned(), window, cx)),
            "ok" => self.submit(window, cx),
            _ => {}
        }
        cx.notify();
    }

    pub fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.link.read(cx).value().to_string();
        if self.pending || typed.trim().is_empty() {
            return;
        }
        let Some(code) = parse_invite_code(&typed) else {
            self.error = Some(t("This is not a valid invite link or code.").into_owned());
            cx.notify();
            return;
        };
        self.pending = true;
        self.error = None;
        cx.notify();
        call(
            &self.state,
            window,
            cx,
            move |api| async move { api.invite(&code).await },
            |this: &mut Self, r, window, cx| {
                this.pending = false;
                match r {
                    Ok(invite @ v0::InviteResponse::Server { .. }) => {
                        frame::close(window, cx);
                        open_preview(window, cx, &this.state, invite);
                    }
                    Ok(_) => this.error = Some(t("This invite is not for a server.").into_owned()),
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }
}

impl Render for JoinServer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let empty = self.link.read(cx).value().trim().is_empty();
        let weak = cx.entity().downgrade();
        Frame::new("join-server")
            .title(t("Join a server").into_owned())
            .description(t("Use a code or invite link").into_owned())
            .creation()
            .disabled(self.pending)
            .error(self.error.clone())
            .action(Action::cancel())
            .action(
                Action::new(t("Continue").into_owned())
                    .disabled(empty || self.pending)
                    .on_click(move |window, cx| {
                        weak.update(cx, |v, cx| v.submit(window, cx)).ok();
                    }),
            )
            .child(
                // (lane inputs) a code or link reads left to right in Arabic too
                kit::field("join-link", &self.link)
                    .label(t("Invite code").into_owned())
                    .card()
                    .ltr()
                    .render(window, cx),
            )
    }
}

// --------------------------------------------------------- invite preview

/// Opens the preview of an invite code (fetches it first).
pub fn invite_preview(window: &mut Window, cx: &mut App, state: &Entity<AppState>, code: &str) {
    let Some(code) = parse_invite_code(code) else {
        state.update(cx, |s, cx| {
            s.show_error(
                t("This is not a valid invite link or code.").into_owned(),
                cx,
            )
        });
        return;
    };
    let Some(api) = state.read(cx).api.clone() else {
        return;
    };
    let state = state.clone();
    window
        .spawn(cx, async move |cx| {
            let result = crate::runtime::run(async move { api.invite(&code).await }).await;
            let _ = cx.update(|window, cx| match result {
                Ok(Ok(invite @ v0::InviteResponse::Server { .. })) => {
                    open_preview(window, cx, &state, invite)
                }
                Ok(Ok(_)) => state.update(cx, |s, cx| {
                    s.show_error(t("This invite is not for a server.").into_owned(), cx)
                }),
                Ok(Err(e)) => {
                    state.update(cx, |s, cx| s.show_error(crate::errors::error_text(&e), cx))
                }
                Err(e) => state.update(cx, |s, cx| s.show_error(e.to_string(), cx)),
            });
        })
        .detach();
}

/// The `invite` dialog for a fetched invite (`Invite.tsx`).
pub fn open_preview(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    invite: v0::InviteResponse,
) {
    let view = cx.new(|_| InvitePreview {
        state: state.clone(),
        invite,
        joining: false,
        requested: false,
        error: None,
    });
    frame::open(window, cx, Size::Md, false, view.clone());
    super::set_dev_target(cx, move |cmd, _, window, cx| {
        view.update(cx, |v, cx| {
            if cmd == "ok" {
                v.join(window, cx)
            }
        })
    });
}

pub struct InvitePreview {
    state: Entity<AppState>,
    invite: v0::InviteResponse,
    joining: bool,
    requested: bool,
    error: Option<String>,
}

impl InvitePreview {
    fn join(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let v0::InviteResponse::Server {
            code, server_id, ..
        } = &self.invite
        else {
            return;
        };
        // already a member: open it
        if self.state.read(cx).store.servers.contains_key(server_id) {
            let id = server_id.clone();
            self.state.update(cx, |s, cx| s.open_server(&id, cx));
            frame::close(window, cx);
            return;
        }
        if self.joining {
            return;
        }
        self.joining = true;
        self.error = None;
        cx.notify();
        let code = code.clone();
        call(
            &self.state,
            window,
            cx,
            move |api| async move { api.join_invite(&code).await },
            |this: &mut Self, r, window, cx| {
                this.joining = false;
                match r {
                    Ok(v0::InviteJoinResponse::Server { server, channels }) => {
                        this.state
                            .update(cx, |s, cx| s.joined_server(server, channels, cx));
                        frame::close(window, cx);
                    }
                    // a request was recorded: the dialog stays to say so
                    Ok(v0::InviteJoinResponse::JoinRequest { .. }) => this.requested = true,
                    Ok(v0::InviteJoinResponse::Group { channel, .. }) => {
                        let id = channel.id().to_owned();
                        this.state.update(cx, |s, cx| {
                            s.upsert_channel(channel, cx);
                            s.navigate(crate::state::Route::Conversation(id), cx);
                        });
                        frame::close(window, cx);
                    }
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }
}

impl Render for InvitePreview {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let weak = cx.entity().downgrade();
        let (member, approval, icon, name) = {
            let s = self.state.read(cx);
            let v0::InviteResponse::Server {
                server_id,
                server_name,
                server_icon,
                server_access,
                ..
            } = &self.invite
            else {
                return div().into_any_element();
            };
            let member = s.store.servers.contains_key(server_id);
            let approval =
                !member && matches!(server_access, Some(a) if format!("{a:?}") == "Approval");
            (
                member,
                approval,
                server_icon.as_ref().and_then(|f| file_url(s, f)),
                server_name.clone(),
            )
        };

        let text = if self.requested {
            t("Request sent. You'll join this server as soon as someone who runs it approves you.")
                .into_owned()
        } else if member {
            t("You're already part of this server.").into_owned()
        } else if approval {
            t("This server is private. Send a request, and you'll join once someone who runs it approves you.")
                .into_owned()
        } else {
            plain(&t(
                "You've been invited to join this server.<0/>Would you like to join?",
            ))
        };
        let join_label = if member {
            zrzur_i18n::t_ctx("link", "Open")
        } else if approval {
            t("Request to join")
        } else {
            t("Join")
        }
        .into_owned();
        let title = hrow()
            .gap(px(8.))
            .items_center()
            .child(fallback_avatar(icon, &name, 32., cx))
            .child(div().min_w_0().child(name.clone()));
        let frame = Frame::new("invite")
            .title_el(title)
            .disabled(self.joining)
            .error(self.error.clone());
        let frame = if self.requested {
            frame.action(Action::close())
        } else {
            frame.action(Action::cancel()).action(
                Action::new(join_label)
                    .loading(self.joining)
                    .on_click(move |window, cx| {
                        weak.update(cx, |v, cx| v.join(window, cx)).ok();
                    }),
            )
        };
        frame.description(text).into_any_element()
    }
}

// ----------------------------------------------------------- create invite

/// `inviteOptions.ts`: 7 days by default.
const DEFAULT_EXPIRY: Option<u64> = Some(7 * 24 * 3600);
const EXPIRY_CHOICES: [Option<u64>; 7] = [
    Some(1800),
    Some(3600),
    Some(6 * 3600),
    Some(12 * 3600),
    Some(86400),
    DEFAULT_EXPIRY,
    None,
];
const USES_CHOICES: [u32; 7] = [0, 1, 5, 10, 25, 50, 100];

fn expiry_label(choice: Option<u64>) -> String {
    match choice {
        Some(1800) => t("30 minutes"),
        Some(3600) => t("1 hour"),
        Some(21600) => t("6 hours"),
        Some(43200) => t("12 hours"),
        Some(86400) => t("1 day"),
        Some(604800) => t("7 days"),
        _ => t("Never"),
    }
    .into_owned()
}

fn uses_label(n: u32) -> String {
    if n == 0 {
        t("No limit").into_owned()
    } else {
        n.to_string()
    }
}

/// The SDK's `createInvite` body: `max_uses` when limited, `expires` (an
/// ISO time) or `never_expires`.
fn invite_body(expiry: Option<u64>, max_uses: u32) -> serde_json::Value {
    let mut body = serde_json::Map::new();
    if max_uses > 0 {
        body.insert("max_uses".into(), max_uses.into());
    }
    match expiry {
        None => {
            body.insert("never_expires".into(), true.into());
        }
        Some(secs) => {
            let at = chrono::Utc::now() + chrono::Duration::seconds(secs as i64);
            body.insert(
                "expires".into(),
                at.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
                    .into(),
            );
        }
    }
    serde_json::Value::Object(body)
}

/// "Invite friends to …": makes an invite for `channel`, sends it to friends
/// or shows its link with its expiry and use limit.
pub fn create_invite(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    channel: &str,
) -> Entity<CreateInvite> {
    let place = {
        let s = state.read(cx);
        match s.store.channels.get(channel) {
            Some(v0::Channel::TextChannel { server, name, .. }) => s
                .store
                .servers
                .get(server)
                .map(|sv| sv.name.clone())
                .unwrap_or_else(|| name.clone()),
            Some(v0::Channel::Group { name, .. }) => name.clone(),
            _ => String::new(),
        }
    };
    let channel = channel.to_owned();
    let view = cx.new(|cx| {
        let search = cx.new(|cx| {
            InputState::new(window, cx).placeholder(t("Search for friends").into_owned())
        });
        let subs = vec![cx.subscribe_in(
            &search,
            window,
            |_: &mut CreateInvite, _, ev: &InputEvent, _, cx| {
                if let InputEvent::Change = ev {
                    cx.notify();
                }
            },
        )];
        let mut v = CreateInvite {
            state: state.clone(),
            channel,
            place,
            link: None,
            pending: false,
            copied: false,
            search,
            sending: Default::default(),
            sent: Default::default(),
            expiry: DEFAULT_EXPIRY,
            max_uses: 0,
            generation: 0,
            _subs: subs,
        };
        v.generate(window, cx);
        v
    });
    frame::open(window, cx, frame::CARD, false, view.clone());
    super::dev_view(cx, &view, CreateInvite::dev);
    view
}

pub struct CreateInvite {
    state: Entity<AppState>,
    channel: String,
    place: String,
    link: Option<String>,
    pending: bool,
    copied: bool,
    search: Entity<InputState>,
    sending: std::collections::HashSet<String>,
    sent: std::collections::HashSet<String>,
    expiry: Option<u64>,
    max_uses: u32,
    /// the newest request: an older answer that comes late is dropped
    generation: u64,
    _subs: Vec<Subscription>,
}

impl CreateInvite {
    /// Sends the link to a friend in their DM (the web's "Invite" button).
    fn send_to(&mut self, user: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(link) = self.link.clone() else {
            return;
        };
        if self.sent.contains(&user) || !self.sending.insert(user.clone()) {
            return;
        }
        cx.notify();
        let Ok(body) =
            serde_json::from_value::<v0::DataMessageSend>(serde_json::json!({ "content": link }))
        else {
            return;
        };
        let u = user.clone();
        call(
            &self.state,
            window,
            cx,
            move |api| async move {
                let dm = api.open_dm(&u).await?;
                api.send_message(dm.id(), &body, None).await
            },
            move |this: &mut Self, r, _, cx| {
                this.sending.remove(&user);
                match r {
                    Ok(_) => {
                        this.sent.insert(user);
                    }
                    Err(e) => this.state.update(cx, |s, cx| s.show_error(e, cx)),
                }
                cx.notify();
            },
        );
    }

    /// Development commands: `ok` copies the link, `expiry <secs|never>`,
    /// `uses <n>`, `search <text>`.
    pub fn dev(&mut self, cmd: &str, arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            "ok" => self.copy_link(window, cx),
            "expiry" => {
                let e = arg.parse::<u64>().ok();
                self.choose(window, cx, |v| v.expiry = e);
            }
            "uses" => {
                let n = arg.parse::<u32>().unwrap_or(0);
                self.choose(window, cx, |v| v.max_uses = n);
            }
            "search" => self
                .search
                .update(cx, |s, cx| s.set_value(arg.to_owned(), window, cx)),
            _ => {}
        }
        cx.notify();
    }

    fn copy_link(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(l) = self.link.clone() else { return };
        copy(cx, l);
        self.copied = true;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_secs(2))
                .await;
            let _ = this.update(cx, |v, cx| {
                v.copied = false;
                cx.notify();
            });
        })
        .detach();
    }

    /// A changed choice makes a new link (the old one keeps its own rules).
    fn choose(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        apply: impl FnOnce(&mut Self),
    ) {
        apply(self);
        self.link = None;
        self.sent.clear();
        self.generate(window, cx);
    }

    fn generate(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.generation += 1;
        let generation = self.generation;
        self.pending = true;
        let channel = self.channel.clone();
        let body = invite_body(self.expiry, self.max_uses);
        call(
            &self.state,
            window,
            cx,
            move |api| async move { api.create_invite_with(&channel, &body).await },
            move |this: &mut Self, r, _, cx| {
                if generation != this.generation {
                    return;
                }
                this.pending = false;
                match r {
                    Ok(v0::Invite::Server { code, .. } | v0::Invite::Group { code, .. }) => {
                        this.link = Some(invite_link(&code))
                    }
                    Err(e) => this.state.update(cx, |s, cx| s.show_error(e, cx)),
                }
                cx.notify();
            },
        );
    }

    fn friend_row(
        &self,
        i: usize,
        (id, name, username, pic): (String, String, String, Option<String>),
        weak: gpui::WeakEntity<Self>,
        cx: &App,
    ) -> gpui::AnyElement {
        let p = colors(cx);
        let sent = self.sent.contains(&id);
        let sending = self.sending.contains(&id);
        let off = self.link.is_none() || sent || sending;
        let accent = p.accent;
        let fg = p.fg_primary;
        let button = hrow()
            .id(SharedString::from(format!("send-invite:{id}")))
            .flex_none()
            .h(px(32.))
            .px(px(14.))
            .gap(px(6.))
            .items_center()
            .justify_center()
            .rounded(px(8.))
            .text_size(px(13.))
            .font_weight(FontWeight::BOLD)
            .border_1()
            .when(sent, |d| {
                d.border_color(live().opacity(0.38))
                    .text_color(live())
                    .bg(live().opacity(0.14))
                    .child(Icon::new(L::Check).size(px(14.)))
                    .child(t("Sent").into_owned())
            })
            .when(!sent, |d| {
                d.text_color(fg)
                    .bg(crate::ui::frame::tok::current().btn_surface_bg.top)
                    .border_color(fg.opacity(0.10))
                    .when(sending, |d| d.opacity(0.6))
                    .child(t("Invite").into_owned())
            })
            .when(!off, move |d| {
                d.cursor_pointer()
                    .hover(move |d| d.border_color(accent).bg(frame::float_button_hover()))
                    .on_click(move |_, window, cx| {
                        let u = id.clone();
                        weak.update(cx, |v, cx| v.send_to(u, window, cx)).ok();
                    })
            });
        hrow()
            .flex_none()
            .min_h(px(52.))
            .py(px(8.))
            .px(px(4.))
            .gap(px(10.))
            .items_center()
            .when(i > 0, |d| {
                d.border_t_1().border_color(parts::border_subtle())
            })
            .child(fallback_avatar(pic, &name, 32., cx))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .when(is_rtl(), |d| d.items_end())
                    .child(
                        div()
                            .max_w_full()
                            .truncate()
                            .text_size(px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.fg_primary)
                            .child(name),
                    )
                    .child(
                        div()
                            .max_w_full()
                            .truncate()
                            .text_size(px(12.))
                            .text_color(p.fg_muted)
                            .child(format!("@{username}")),
                    ),
            )
            .child(button)
            .into_any_element()
    }
}

impl Render for CreateInvite {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::ui::stream_privacy::private(crate::ui::stream_privacy::Private::Details, window);
        use zrzur_logic::common::arabic_fold::{any_text_matches, compare_names};
        let p = colors(cx);
        let weak = cx.entity().downgrade();
        let query = self.search.read(cx).value().trim().to_owned();
        let mut friends: Vec<(String, String, String, Option<String>)> = {
            let s = self.state.read(cx);
            s.store
                .friends()
                .into_iter()
                .map(|u| {
                    (
                        u.id.clone(),
                        crate::ui::people::name_in(&s.store, &u.id, None),
                        u.username.clone(),
                        crate::ui::avatar::user_avatar(s, &u.id, None),
                    )
                })
                .filter(|(_, n, u, _)| {
                    query.is_empty()
                        || any_text_matches(&[Some(u.as_str()), Some(n.as_str())], &query)
                })
                .collect()
        };
        friends.sort_by(|a, b| compare_names(&a.1, &b.1));
        friends.truncate(50);

        let field_border = parts::field_border();
        let field_hover = parts::field_border_hover();
        // the search field (`Search`: 44 high, 14 inline, radius 10)
        let search = hrow()
            .id("invite-search")
            .flex_none()
            .w_full()
            .h(px(44.))
            .px(px(14.))
            .gap(px(10.))
            .items_center()
            .rounded(px(crate::ui::kit::shape::field()))
            .bg(p.field)
            .border_1()
            .border_color(field_border)
            .hover(move |d| d.border_color(field_hover))
            .text_color(p.fg_muted)
            .text_size(px(14.))
            .child(Icon::new(L::Search).size(px(16.)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_color(p.fg_primary)
                    .child(Input::new(&self.search).appearance(false).w_full()),
            );

        let list: gpui::AnyElement = if friends.is_empty() {
            div()
                .flex_none()
                .mx(px(2.))
                .mt(px(2.))
                .when(is_rtl(), |d| d.text_right())
                .text_size(px(13.))
                .text_color(p.fg_muted)
                .child(
                    if query.is_empty() {
                        t("Add some friends first, or share the link below.")
                    } else {
                        t("No friends match your search.")
                    }
                    .into_owned(),
                )
                .into_any_element()
        } else {
            let rows: Vec<gpui::AnyElement> = friends
                .into_iter()
                .enumerate()
                .map(|(i, f)| self.friend_row(i, f, weak.clone(), cx))
                .collect();
            v_flex()
                .id("invite-friends")
                .flex_1()
                .min_h(px(112.))
                .max_h(px(260.))
                .overflow_y_scroll()
                .px(px(8.))
                .py(px(4.))
                .rounded(px(frame::BOX_RADIUS))
                .bg(frame::box_bg())
                .border_1()
                .border_color(frame::box_border())
                .children(rows)
                .into_any_element()
        };

        // the link row (`LinkRow`: a box, link icon, the link, Copy)
        let shown = if self.pending {
            t("Generating invite…").into_owned()
        } else {
            self.link.clone().unwrap_or_default()
        };
        let has_link = self.link.is_some();
        let copied = self.copied;
        let w_copy = weak.clone();
        let accent = crate::ui::frame::tok::current().accent_fill;
        let copy_button = hrow()
            .id("copy-invite")
            .flex_none()
            .h(px(34.))
            .min_w(px(84.))
            .px(px(16.))
            .gap(px(6.))
            .items_center()
            .justify_center()
            // the box's own corner, less its edge and the 4 px around the button
            .rounded(px(frame::BOX_RADIUS - 5.))
            .text_size(px(14.))
            .font_weight(FontWeight::BOLD)
            .when(copied, |d| {
                d.text_color(live())
                    .bg(live().opacity(0.16))
                    .border_1()
                    .border_color(live().opacity(0.40))
                    .child(Icon::new(L::Check).size(px(16.)))
                    .child(t("Copied").into_owned())
            })
            // no link yet: a quiet button, not a faded accent one
            .when(!copied && !has_link, |d| {
                d.text_color(p.fg_muted)
                    .bg(p.hover)
                    .child(t("Copy").into_owned())
            })
            .when(!copied && has_link, move |d| {
                // (lane kit, review item 4) the Filled look when it can be pressed;
                // no glow: it sits inside the box
                d.text_color(crate::ui::frame::tok::current().on_accent)
                    .bg(accent)
                    .child(t("Copy").into_owned())
                    .map(crate::ui::kit::button::filled_look)
                    .shadow(vec![])
            })
            .when(has_link, move |d| {
                d.cursor_pointer().on_click(move |_, window, cx| {
                    w_copy.update(cx, |v, cx| v.copy_link(window, cx)).ok();
                })
            });
        let link_row = hrow()
            .flex_none()
            .w_full()
            .h(px(44.))
            .when(!is_rtl(), |d| d.pl(px(14.)).pr(px(4.)))
            .when(is_rtl(), |d| d.pr(px(14.)).pl(px(4.)))
            .gap(px(10.))
            .items_center()
            .rounded(px(frame::BOX_RADIUS))
            .bg(frame::box_bg())
            .border_1()
            .border_color(frame::box_border())
            .text_color(p.fg_muted)
            .child(Icon::new(L::Link).size(px(16.)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(14.))
                    .text_color(p.fg_primary)
                    .child(shown),
            )
            .child(copy_button);

        // the two choices (`Choices`: two columns, gap 8)
        let expiry = self.expiry;
        let w_exp = weak.clone();
        let expiry_select = invite_choice(
            &p,
            "invite-expiry",
            t("Expires after").into_owned(),
            expiry_label(expiry),
            move |mut menu, _, _| {
                for choice in EXPIRY_CHOICES {
                    let w = w_exp.clone();
                    menu = menu.item(
                        SelectItem::new(expiry_label(choice))
                            .checked(choice == expiry)
                            .on_click(move |_, window, cx| {
                                w.update(cx, |v, cx| v.choose(window, cx, |v| v.expiry = choice))
                                    .ok();
                            }),
                    );
                }
                menu
            },
        );
        let uses = self.max_uses;
        let w_uses = weak.clone();
        let uses_select = invite_choice(
            &p,
            "invite-uses",
            t("Max uses").into_owned(),
            uses_label(uses),
            move |mut menu, _, _| {
                for choice in USES_CHOICES {
                    let w = w_uses.clone();
                    menu = menu.item(
                        SelectItem::new(uses_label(choice))
                            .checked(choice == uses)
                            .on_click(move |_, window, cx| {
                                w.update(cx, |v, cx| v.choose(window, cx, |v| v.max_uses = choice))
                                    .ok();
                            }),
                    );
                }
                menu
            },
        );
        let choices = hrow()
            .flex_none()
            .w_full()
            .gap(px(8.))
            .when(self.pending, |d| d.opacity(0.5))
            .child(div().flex_1().min_w_0().child(expiry_select))
            .child(div().flex_1().min_w_0().child(uses_select));
        let note = match expiry {
            None => t("This link never expires.").into_owned(),
            Some(_) => tf("This link expires after {0}.", &[arg(expiry_label(expiry))]),
        };

        Frame::new("create-invite")
            .title(tf(
                "Invite friends to {0}",
                &[arg(crate::ui::pages::applications::isolate(&self.place))],
            ) /* (lane sweep) */)
            .description(t("Send it straight to a friend, or share the link.").into_owned())
            .max_height(680.)
            .child(
                v_flex()
                    .w_full()
                    .gap(px(10.))
                    .child(search)
                    .child(list)
                    .child(
                        div()
                            .flex_none()
                            .mt(px(8.))
                            .text_size(px(12.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(p.fg_secondary)
                            .when(is_rtl(), |d| d.text_right())
                            .child(t("Or send an invite link to a friend").into_owned()),
                    )
                    .child(link_row)
                    .child(choices)
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(13.))
                            .text_color(p.fg_muted)
                            .when(is_rtl(), |d| d.text_right())
                            .child(note),
                    ),
            )
    }
}

// ------------------------------------------------------------ leave server

/// "Leave …?" with "Don't notify others that you've left".
pub fn leave_server(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    server: &str,
) -> Entity<LeaveServer> {
    let name = state
        .read(cx)
        .store
        .servers
        .get(server)
        .map(|s| s.name.clone())
        .unwrap_or_default();
    let view = cx.new(|_| LeaveServer {
        state: state.clone(),
        server: server.to_owned(),
        name,
        silent: false,
        busy: false,
        error: None,
    });
    frame::open(window, cx, Size::Sm, false, view.clone());
    super::dev_view(cx, &view, LeaveServer::dev);
    view
}

pub struct LeaveServer {
    state: Entity<AppState>,
    server: String,
    name: String,
    silent: bool,
    busy: bool,
    error: Option<String>,
}

impl LeaveServer {
    /// Development commands: `check`, `ok`.
    pub fn dev(&mut self, cmd: &str, _arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            "check" => self.silent = !self.silent,
            "ok" => self.leave(window, cx),
            _ => {}
        }
        cx.notify();
    }

    fn leave(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        cx.notify();
        let (id, silent) = (self.server.clone(), self.silent);
        call(
            &self.state,
            window,
            cx,
            move |api| async move { api.leave_server(&id, silent).await },
            |this: &mut Self, r, window, cx| {
                this.busy = false;
                match r {
                    Ok(()) => {
                        let id = this.server.clone();
                        this.state.update(cx, |s, cx| s.forget_server(&id, cx));
                        frame::close(window, cx);
                    }
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }
}

impl Render for LeaveServer {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let weak = cx.entity().downgrade();
        let w2 = weak.clone();
        Frame::new("leave-server")
            .description(t("You won't be able to rejoin unless you are re-invited.").into_owned())
            .title(tf(
                "Leave {0}?",
                &[arg(crate::ui::pages::applications::isolate(&self.name))],
            ) /* (lane sweep) */)
            .danger()
            .disabled(self.busy)
            .error(self.error.clone())
            .action(Action::cancel())
            .action(
                Action::new(t("Leave").into_owned())
                    .icon(L::LogOut)
                    .variant(ActionVariant::Destructive)
                    .loading(self.busy)
                    .on_click(move |window, cx| {
                        weak.update(cx, |v, cx| v.leave(window, cx)).ok();
                    }),
            )
            .child(frame::column().child(kit::checkbox(
                "leave-silent",
                self.silent,
                self.busy,
                t("Don't notify others that you've left").into_owned(),
                cx,
                move |v, _, cx| {
                    w2.update(cx, |this, cx| {
                        this.silent = v;
                        cx.notify();
                    })
                    .ok();
                },
            )))
    }
}

/// Development command `modal <name> [args]` for the dialogs in this file
/// that `shell.rs` does not name itself (`create-group-or-server`,
/// `create-server`, `create-or-join`); false for other names.
pub fn dev_open(
    name: &str,
    args: &[&str],
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
) -> bool {
    let _ = args;
    match name {
        "create-group-or-server" => {
            open_create_group_or_server(window, cx, state);
        }
        "create-server" | "create-or-join" => {
            open_create_server(window, cx, state);
        }
        _ => return false,
    }
    true
}

/// `Choice` of CreateInvite.tsx: 12/600 secondary label, 4 above the
/// select; the two share the row (`Choices`: 1fr 1fr, gap 8) of the
/// 440 dialog's content.
fn invite_choice(
    p: &crate::theme::Palette,
    id: &'static str,
    label: String,
    value: String,
    menu: impl Fn(SelectMenu, &mut Window, &mut gpui::App) -> SelectMenu + 'static,
) -> gpui::Div {
    v_flex()
        .w_full()
        .gap(px(4.))
        .when(is_rtl(), |d| d.items_end())
        .child(
            div()
                .when(is_rtl(), |d| d.text_right())
                .text_size(px(12.))
                .line_height(px(16.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(p.fg_secondary)
                .child(label),
        )
        .child(crate::ui::settings::parts::select(p, id, value, 216., menu))
}

//! Server dialogs: make a server (`CreateServerFlow`, its own-server path),
//! join one with a code (`JoinServer`), the invite preview (`Invite`),
//! invite people (`CreateInvite`) and leave (`LeaveServer`).

use gpui::{
    App, AppContext, Context, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement, Render, SharedString,
    StatefulInteractiveElement, Styled,
    StyledImage, Subscription, Window, div, prelude::FluentBuilder, px,
};
use gpui_component::{
    Disableable as _, Icon, Sizable as _, WindowExt as _,
    button::{Button, ButtonVariants as _},
    checkbox::Checkbox,
    h_flex,
    input::{Input, InputEvent, InputState},
    v_flex,
};
use gpui_kit_assets::IconName as L;
use zrzur_core::models as v0;
use zrzur_i18n::{t, t_args};

use super::{call, copy, error_line, footer, invite_link, label, parse_invite_code, plain, show};
use crate::state::AppState;
use crate::ui::avatar::{file_url, initials};
use crate::ui::{arg, colors, tf};

// ------------------------------------------------------------- add server

/// "Add a server": name your own server, or go to joining with an invite.
pub fn add_server(window: &mut Window, cx: &mut App, state: &Entity<AppState>) -> Entity<AddServer> {
    let view = cx.new(|cx| AddServer::new(state.clone(), window, cx));
    show(window, cx, Some(t("Make your server").into_owned()), 460., view.clone());
    view.read(cx).name.clone().update(cx, |s, cx| s.focus(window, cx));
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
            s.store.me.clone().map(|id| s.store.display_name(&id, None)).unwrap_or_default()
        };
        let empty = t_args("{name}'s server", &[("name", "".into())]);
        let room = NAME_LIMIT.saturating_sub(empty.chars().count());
        let default = t_args("{name}'s server", &[("name", clip(&me, room).trim().to_owned().into())]).trim().to_owned();
        let name = cx.new(|cx| InputState::new(window, cx).default_value(default));
        let subs = vec![cx.subscribe_in(&name, window, |this: &mut Self, _, ev: &InputEvent, window, cx| match ev {
            InputEvent::PressEnter { .. } => this.create(window, cx),
            InputEvent::Change => cx.notify(),
            _ => {}
        })];
        Self { state, name, agreed: false, busy: false, error: None, _subs: subs }
    }

    /// Development commands: `type <name>`, `check`, `ok`.
    pub fn dev(&mut self, cmd: &str, arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            "type" => self.name.update(cx, |s, cx| s.set_value(arg.to_owned(), window, cx)),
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
        let body: v0::DataCreateServer = match serde_json::from_value(serde_json::json!({ "name": self.typed(cx) })) {
            Ok(b) => b,
            Err(_) => return,
        };
        self.busy = true;
        self.error = None;
        cx.notify();
        call(&self.state, window, cx, move |api| async move { api.create_server(&body).await }, |this: &mut Self, r, window, cx| {
            this.busy = false;
            match r {
                Ok(created) => {
                    this.state.update(cx, |s, cx| s.joined_server(created.server, created.channels, cx));
                    window.close_dialog(cx);
                }
                Err(e) => this.error = Some(e),
            }
            cx.notify();
        });
    }
}

impl Render for AddServer {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let can = self.can_create(cx);
        let agreed = self.agreed;
        let state = self.state.clone();
        v_flex()
            .gap_3()
            .child(v_flex().child(label(cx, t("Server name").into_owned())).child(Input::new(&self.name).disabled(self.busy)))
            .child(
                Checkbox::new("server-rules")
                    .checked(agreed)
                    .disabled(self.busy)
                    .label(plain(&t("I agree to <0>Zrzur's rules for server owners</0>")))
                    .on_click(cx.listener(|this, checked: &bool, _, cx| {
                        this.agreed = *checked;
                        cx.notify();
                    })),
            )
            .child(error_line(cx, self.error.as_ref()))
            .child(
                h_flex()
                    .w_full()
                    .pt_3()
                    .gap_2()
                    .border_t_1()
                    .border_color(p.border_soft)
                    .child(div().text_sm().text_color(p.fg_muted).child(t("Got an invite?").into_owned()))
                    .child(
                        Button::new("join-instead")
                            .link()
                            .small()
                            .label(t("Join with an invite").into_owned())
                            .disabled(self.busy)
                            .on_click(move |_, window, cx| {
                                window.close_dialog(cx);
                                join_server(window, cx, &state);
                            }),
                    ),
            )
            .child(
                footer()
                    .child(
                        Button::new("cancel")
                            .ghost()
                            .label(t("Cancel").into_owned())
                            .disabled(self.busy)
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    )
                    .child(
                        Button::new("create")
                            .primary()
                            .label(if self.busy { t("Setting up…") } else { t("Create") }.into_owned())
                            .loading(self.busy)
                            .disabled(!can)
                            .on_click(cx.listener(|this, _, window, cx| this.create(window, cx))),
                    ),
            )
    }
}

// ------------------------------------------------------------ join server

/// "Join a server": a code or invite link, then the invite preview.
pub fn join_server(window: &mut Window, cx: &mut App, state: &Entity<AppState>) -> Entity<JoinServer> {
    let view = cx.new(|cx| JoinServer::new(state.clone(), window, cx));
    show(window, cx, Some(t("Join a server").into_owned()), 420., view.clone());
    view.read(cx).link.clone().update(cx, |s, cx| s.focus(window, cx));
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
        let subs = vec![cx.subscribe_in(&link, window, |this: &mut Self, _, ev: &InputEvent, window, cx| match ev {
            InputEvent::PressEnter { .. } => this.submit(window, cx),
            InputEvent::Change => cx.notify(),
            _ => {}
        })];
        Self { state, link, pending: false, error: None, _subs: subs }
    }

    /// Development commands: `type <link>`, `ok`.
    pub fn dev(&mut self, cmd: &str, arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            "type" => self.link.update(cx, |s, cx| s.set_value(arg.to_owned(), window, cx)),
            "ok" => self.submit(window, cx),
            _ => {}
        }
        cx.notify();
    }

    pub fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.pending {
            return;
        }
        let Some(code) = parse_invite_code(&self.link.read(cx).value()) else {
            self.error = Some(t("This is not a valid invite link or code.").into_owned());
            cx.notify();
            return;
        };
        self.pending = true;
        self.error = None;
        cx.notify();
        call(&self.state, window, cx, move |api| async move { api.invite(&code).await }, |this: &mut Self, r, window, cx| {
            this.pending = false;
            match r {
                Ok(invite @ v0::InviteResponse::Server { .. }) => {
                    window.close_dialog(cx);
                    open_preview(window, cx, &this.state, invite);
                }
                Ok(_) => this.error = Some(t("This invite is not for a server.").into_owned()),
                Err(e) => this.error = Some(e),
            }
            cx.notify();
        });
    }
}

impl Render for JoinServer {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let empty = self.link.read(cx).value().trim().is_empty();
        v_flex()
            .gap_3()
            .child(div().text_sm().text_color(p.fg_secondary).child(t("Use a code or invite link").into_owned()))
            .child(v_flex().child(label(cx, t("Code").into_owned())).child(Input::new(&self.link).disabled(self.pending)))
            .child(error_line(cx, self.error.as_ref()))
            .child(
                footer()
                    .child(Button::new("close").ghost().label(t("Close").into_owned()).on_click(|_, window, cx| window.close_dialog(cx)))
                    .child(
                        Button::new("continue")
                            .primary()
                            .label(t("Continue").into_owned())
                            .loading(self.pending)
                            .disabled(empty || self.pending)
                            .on_click(cx.listener(|this, _, window, cx| this.submit(window, cx))),
                    ),
            )
    }
}

// --------------------------------------------------------- invite preview

/// Opens the preview of an invite code (fetches it first).
pub fn invite_preview(window: &mut Window, cx: &mut App, state: &Entity<AppState>, code: &str) {
    let Some(code) = parse_invite_code(code) else {
        state.update(cx, |s, cx| s.show_error(t("This is not a valid invite link or code.").into_owned(), cx));
        return;
    };
    let Some(api) = state.read(cx).api.clone() else { return };
    let state = state.clone();
    window
        .spawn(cx, async move |cx| {
            let result = crate::runtime::run(async move { api.invite(&code).await }).await;
            let _ = cx.update(|window, cx| match result {
                Ok(Ok(invite @ v0::InviteResponse::Server { .. })) => open_preview(window, cx, &state, invite),
                Ok(Ok(_)) => state.update(cx, |s, cx| s.show_error(t("This invite is not for a server.").into_owned(), cx)),
                Ok(Err(e)) => state.update(cx, |s, cx| s.show_error(crate::errors::error_text(&e), cx)),
                Err(e) => state.update(cx, |s, cx| s.show_error(e.to_string(), cx)),
            });
        })
        .detach();
}

fn open_preview(window: &mut Window, cx: &mut App, state: &Entity<AppState>, invite: v0::InviteResponse) {
    let view = cx.new(|_| InvitePreview { state: state.clone(), invite, joining: false, requested: false, error: None });
    show(window, cx, None, 420., view.clone());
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
        let v0::InviteResponse::Server { code, server_id, .. } = &self.invite else { return };
        // already a member: open it
        if self.state.read(cx).store.servers.contains_key(server_id) {
            let id = server_id.clone();
            self.state.update(cx, |s, cx| s.open_server(&id, cx));
            window.close_dialog(cx);
            return;
        }
        if self.joining {
            return;
        }
        self.joining = true;
        self.error = None;
        cx.notify();
        let code = code.clone();
        call(&self.state, window, cx, move |api| async move { api.join_invite(&code).await }, |this: &mut Self, r, window, cx| {
            this.joining = false;
            match r {
                Ok(v0::InviteJoinResponse::Server { server, channels }) => {
                    this.state.update(cx, |s, cx| s.joined_server(server, channels, cx));
                    window.close_dialog(cx);
                }
                Ok(v0::InviteJoinResponse::JoinRequest { .. }) => this.requested = true,
                Ok(v0::InviteJoinResponse::Group { channel, .. }) => {
                    let id = channel.id().to_owned();
                    this.state.update(cx, |s, cx| {
                        s.upsert_channel(channel, cx);
                        s.navigate(crate::state::Route::Conversation(id), cx);
                    });
                    window.close_dialog(cx);
                }
                Err(e) => this.error = Some(e),
            }
            cx.notify();
        });
    }
}

impl Render for InvitePreview {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let s = self.state.read(cx);
        let v0::InviteResponse::Server {
            server_id, server_name, server_icon, server_banner, member_count, server_access, server_description, user_name, ..
        } = &self.invite
        else {
            return div().into_any_element();
        };
        let member = s.store.servers.contains_key(server_id);
        let approval = matches!(server_access, Some(a) if format!("{a:?}") == "Approval");
        let icon = server_icon.as_ref().and_then(|f| file_url(s, f));
        let banner = server_banner.as_ref().and_then(|f| file_url(s, f));

        let text = if self.requested {
            t("Request sent. You'll join this server as soon as someone who runs it approves you.").into_owned()
        } else if member {
            t("You're already part of this server.").into_owned()
        } else if approval {
            t("This server is private. Send a request, and you'll join once someone who runs it approves you.").into_owned()
        } else {
            plain(&t("You've been invited to join this server.<0/>Would you like to join?"))
        };
        let join_label = if member {
            t("Open")
        } else if approval {
            t("Request to join")
        } else {
            t("Join")
        }
        .into_owned();

        let icon_el = match icon {
            Some(url) => gpui::img(SharedString::from(url)).size_full().object_fit(gpui::ObjectFit::Cover).into_any_element(),
            None => div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(p.accent)
                .text_color(gpui::white())
                .font_weight(FontWeight::SEMIBOLD)
                .child(initials(server_name))
                .into_any_element(),
        };
        let members =
            t_args("{members, plural, one {# member} other {# members}}", &[("members", (*member_count).max(0).into())]);

        v_flex()
            .gap_3()
            .when_some(banner, |d, url| {
                d.child(
                    gpui::img(SharedString::from(url)).w_full().h(px(110.)).rounded(px(8.)).object_fit(gpui::ObjectFit::Cover),
                )
            })
            .child(
                h_flex()
                    .gap_3()
                    .child(div().size(px(48.)).flex_none().rounded(px(14.)).overflow_hidden().child(icon_el))
                    .child(
                        v_flex()
                            .min_w_0()
                            .child(div().text_lg().font_weight(FontWeight::BOLD).text_color(p.header_primary).truncate().child(server_name.clone()))
                            .child(
                                h_flex()
                                    .gap_1()
                                    .text_xs()
                                    .text_color(p.fg_muted)
                                    .child(div().size(px(8.)).rounded_full().bg(p.fg_muted))
                                    .child(members)
                                    .child(div().px_1().child("·"))
                                    .child(div().truncate().child(user_name.clone())),
                            ),
                    ),
            )
            .when_some(server_description.clone().filter(|d| !d.trim().is_empty()), |d, desc| {
                d.child(div().text_sm().text_color(p.fg_secondary).child(desc))
            })
            .child(div().text_sm().text_color(p.fg_primary).child(text))
            .child(error_line(cx, self.error.as_ref()))
            .child(if self.requested {
                footer().child(Button::new("close").primary().label(t("Close").into_owned()).on_click(|_, window, cx| window.close_dialog(cx)))
            } else {
                footer()
                    .child(Button::new("cancel").ghost().label(t("Cancel").into_owned()).on_click(|_, window, cx| window.close_dialog(cx)))
                    .child(
                        Button::new("join")
                            .primary()
                            .label(join_label)
                            .loading(self.joining)
                            .disabled(self.joining)
                            .on_click(cx.listener(|this, _, window, cx| this.join(window, cx))),
                    )
            })
            .into_any_element()
    }
}

// ----------------------------------------------------------- create invite

/// "Invite friends to …": makes an invite for `channel` and shows its link.
pub fn create_invite(window: &mut Window, cx: &mut App, state: &Entity<AppState>, channel: &str) -> Entity<CreateInvite> {
    let place = {
        let s = state.read(cx);
        match s.store.channels.get(channel) {
            Some(v0::Channel::TextChannel { server, name, .. }) => {
                s.store.servers.get(server).map(|sv| sv.name.clone()).unwrap_or_else(|| name.clone())
            }
            Some(v0::Channel::Group { name, .. }) => name.clone(),
            _ => String::new(),
        }
    };
    let channel = channel.to_owned();
    let view = cx.new(|cx| {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(t("Search for friends").into_owned()));
        let subs = vec![cx.subscribe_in(&search, window, |_: &mut CreateInvite, _, ev: &InputEvent, _, cx| {
            if let InputEvent::Change = ev {
                cx.notify();
            }
        })];
        let mut v = CreateInvite {
            state: state.clone(),
            link: None,
            error: None,
            copied: false,
            search,
            sending: Default::default(),
            sent: Default::default(),
            _subs: subs,
        };
        v.generate(channel, window, cx);
        v
    });
    show(window, cx, Some(tf("Invite friends to {0}", &[arg(place)])), 460., view.clone());
    super::dev_view(cx, &view, CreateInvite::dev);
    view
}

pub struct CreateInvite {
    state: Entity<AppState>,
    link: Option<String>,
    error: Option<String>,
    copied: bool,
    search: Entity<InputState>,
    sending: std::collections::HashSet<String>,
    sent: std::collections::HashSet<String>,
    _subs: Vec<Subscription>,
}

impl CreateInvite {
    /// Sends the link to a friend in their DM (the web's "Invite" button).
    fn send_to(&mut self, user: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(link) = self.link.clone() else { return };
        if !self.sending.insert(user.clone()) {
            return;
        }
        cx.notify();
        let Ok(body) = serde_json::from_value::<v0::DataMessageSend>(serde_json::json!({ "content": link })) else { return };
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
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }

    /// Development commands: `ok` copies the link.
    pub fn dev(&mut self, cmd: &str, _arg: &str, _window: &mut Window, cx: &mut Context<Self>) {
        if cmd == "ok"
            && let Some(l) = self.link.clone()
        {
            copy(cx, l);
            self.copied = true;
            cx.notify();
        }
    }

    fn generate(&mut self, channel: String, window: &mut Window, cx: &mut Context<Self>) {
        call(&self.state, window, cx, move |api| async move { api.create_invite(&channel).await }, |this: &mut Self, r, _, cx| {
            match r {
                Ok(v0::Invite::Server { code, .. } | v0::Invite::Group { code, .. }) => this.link = Some(invite_link(&code)),
                Err(e) => this.error = Some(e),
            }
            cx.notify();
        });
    }
}

impl Render for CreateInvite {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let shown = self.link.clone().unwrap_or_else(|| t("Generating invite…").into_owned());
        let link = self.link.clone();
        // friends, to send the link straight to them
        let s = self.state.read(cx);
        let query = self.search.read(cx).value().trim().to_lowercase();
        let mut friends: Vec<(String, String, Option<String>)> = s
            .store
            .friends()
            .into_iter()
            .map(|u| (u.id.clone(), s.store.display_name(&u.id, None), crate::ui::avatar::user_avatar(s, &u.id, None)))
            .filter(|(_, n, _)| query.is_empty() || n.to_lowercase().contains(&query))
            .collect();
        friends.sort_by_cached_key(|(_, n, _)| n.to_lowercase());
        let any_friends = !s.store.friends().is_empty();
        let mut list = v_flex().id("invite-friends").max_h(px(200.)).overflow_y_scroll().gap_0p5();
        for (id, name, pic) in &friends {
            let sent = self.sent.contains(id);
            let sending = self.sending.contains(id);
            let uid = id.clone();
            list = list.child(
                h_flex()
                    .h(px(40.))
                    .px_2()
                    .gap_3()
                    .rounded(px(6.))
                    .child(crate::ui::avatar::avatar(pic.clone(), 28., &p, None))
                    .child(div().flex_1().min_w_0().truncate().text_sm().text_color(p.fg_primary).child(name.clone()))
                    .child(
                        Button::new(SharedString::from(format!("send-invite:{id}")))
                            .small()
                            .when(sent, |b| b.ghost().icon(Icon::new(L::Check)))
                            .when(!sent, |b| b.outline())
                            .label(if sent { t("Sent") } else { t("Invite") }.into_owned())
                            .loading(sending)
                            .disabled(sent || sending || self.link.is_none())
                            .on_click(cx.listener(move |this, _, window, cx| this.send_to(uid.clone(), window, cx))),
                    ),
            );
        }
        if friends.is_empty() && any_friends {
            list = list.child(div().py_2().text_sm().text_color(p.fg_muted).child(t("No friends match your search.").into_owned()));
        }
        v_flex()
            .gap_2()
            .child(div().text_sm().text_color(p.fg_secondary).child(t("Send it straight to a friend, or share the link.").into_owned()))
            .when(any_friends, |d| d.child(Input::new(&self.search).small()).child(list))
            .child(label(cx, t("Or send an invite link to a friend").into_owned()))
            .child(
                h_flex()
                    .gap_2()
                    .pl_3()
                    .pr_1()
                    .py_1()
                    .rounded(px(8.))
                    .bg(p.field)
                    .border_1()
                    .border_color(p.border_soft)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_sm()
                            .text_color(if self.link.is_some() { p.fg_primary } else { p.fg_muted })
                            .child(shown),
                    )
                    .child(
                        Button::new("copy-invite")
                            .primary()
                            .small()
                            .icon(Icon::new(if self.copied { L::Check } else { L::Copy }))
                            .label(if self.copied { t("Copied") } else { t("Copy") }.into_owned())
                            .disabled(link.is_none())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(l) = &link {
                                    copy(cx, l.clone());
                                    this.copied = true;
                                    cx.notify();
                                }
                            })),
                    ),
            )
            .child(div().text_xs().text_color(p.fg_muted).child(t("This link never expires.").into_owned()))
            .child(error_line(cx, self.error.as_ref()))
            .child(footer().child(Button::new("done").ghost().label(t("Close").into_owned()).on_click(|_, window, cx| window.close_dialog(cx))))
    }
}

// ------------------------------------------------------------ leave server

/// "Leave …?" with "Don't notify others that you've left".
pub fn leave_server(window: &mut Window, cx: &mut App, state: &Entity<AppState>, server: &str) -> Entity<LeaveServer> {
    let name = state.read(cx).store.servers.get(server).map(|s| s.name.clone()).unwrap_or_default();
    let view = cx.new(|_| LeaveServer { state: state.clone(), server: server.to_owned(), silent: false, busy: false, error: None });
    show(window, cx, Some(tf("Leave {0}?", &[arg(name)])), 420., view.clone());
    super::dev_view(cx, &view, LeaveServer::dev);
    view
}

pub struct LeaveServer {
    state: Entity<AppState>,
    server: String,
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
        call(&self.state, window, cx, move |api| async move { api.leave_server(&id, silent).await }, |this: &mut Self, r, window, cx| {
            this.busy = false;
            match r {
                Ok(()) => {
                    let id = this.server.clone();
                    this.state.update(cx, |s, cx| s.forget_server(&id, cx));
                    window.close_dialog(cx);
                }
                Err(e) => this.error = Some(e),
            }
            cx.notify();
        });
    }
}

impl Render for LeaveServer {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        v_flex()
            .gap_3()
            .child(div().text_sm().text_color(p.fg_secondary).child(t("You won't be able to rejoin unless you are re-invited.").into_owned()))
            .child(
                Checkbox::new("leave-silent")
                    .checked(self.silent)
                    .label(t("Don't notify others that you've left").into_owned())
                    .on_click(cx.listener(|this, checked: &bool, _, cx| {
                        this.silent = *checked;
                        cx.notify();
                    })),
            )
            .child(error_line(cx, self.error.as_ref()))
            .child(
                footer()
                    .child(Button::new("cancel").ghost().label(t("Cancel").into_owned()).on_click(|_, window, cx| window.close_dialog(cx)))
                    .child(
                        Button::new("leave")
                            .danger()
                            .icon(Icon::new(L::LogOut))
                            .label(t("Leave").into_owned())
                            .loading(self.busy)
                            .disabled(self.busy)
                            .on_click(cx.listener(|this, _, window, cx| this.leave(window, cx))),
                    ),
            )
    }
}

/// Development command `modal <name> [args]` for the dialogs in this file;
/// false when the name is not one of them.
pub fn dev_open(
    name: &str,
    args: &[&str],
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
) -> bool {
    let _ = (name, args, window, cx, state);
    false
}

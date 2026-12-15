//! A server's own dialogs, ported 1:1 from `components/modal/modals/`:
//! `ServerInfo` ([`open_server_info`]), `ServerIdentity` (your nickname,
//! pronouns and avatar in one server, or a moderator changing someone's
//! nickname: [`open_server_identity`]), `EditServerFolder` (a rail folder's
//! name and colour: [`open_edit_folder`]) and `DeleteServer`
//! ([`open_delete_server`], behind the MFA ticket flow).
//!
//! Every dialog draws itself with the shared [`frame::Frame`] (the web's
//! `Dialog.tsx`). The web's `showError` (an error dialog over this one) is
//! the frame's inline error line here, as in the other dialogs of the lane.

use std::path::PathBuf;
use std::time::Duration;

use gpui::{
    AnyElement, App, AppContext, Context, Entity, FontWeight, Hsla, InteractiveElement,
    IntoElement, ObjectFit, ParentElement, PathPromptOptions, Render, SharedString,
    StatefulInteractiveElement, Styled, StyledImage, Window, div, img, prelude::FluentBuilder, px,
};
use gpui_component::{Icon, WindowExt as _, input::InputState, v_flex};
use gpui_kit_assets::IconName as L;
use serde_json::{Value, json};
use zrzur_core::models as v0;
use zrzur_core::permissions::{self as perms, Permission};
use zrzur_i18n::t;

use super::frame::{self, Action, ActionVariant, Frame, Size};
use super::{call, kit};
use crate::state::{AppState, SettingsTarget};
use crate::ui::avatar::{avatar, file_url, initials, user_avatar};
use crate::ui::menus::hooks::{self, Dialog};
use crate::ui::menus::prefs;
use crate::ui::settings::parts::{self, Variant, hrow};
use crate::ui::settings::server::layout;
use crate::ui::{arg, colors, tf};

/// Development command `modal <name> [args]` for the dialogs in this file;
/// false when the name is not one of them.
///
/// - `modal server-info <server|@>`
/// - `modal server-identity <server|@> [user]` (yourself by default)
/// - `modal edit-folder <folder-id|first>`
/// - `modal delete-server <server|@>`
pub fn dev_open(
    name: &str,
    args: &[&str],
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
) -> bool {
    let server = |cx: &App| {
        let a = args.first().copied().unwrap_or("@");
        if a == "@" {
            state.read(cx).current_server().map(str::to_owned)
        } else {
            Some(a.to_owned())
        }
    };
    match name {
        "server-info" => {
            if let Some(s) = server(cx) {
                open_server_info(window, cx, state, &s);
            }
            true
        }
        "server-identity" => {
            let user = args
                .get(1)
                .map(|u| (*u).to_owned())
                .or_else(|| state.read(cx).store.me.clone());
            if let (Some(s), Some(u)) = (server(cx), user) {
                open_server_identity(window, cx, state, &s, &u);
            }
            true
        }
        "edit-folder" => {
            prefs::ensure(state, cx);
            let a = args.first().copied().unwrap_or("first");
            let list = prefs::folders(cx);
            let id = list
                .iter()
                .find(|f| f.id == a)
                .or_else(|| if a == "first" { list.first() } else { None })
                .map(|f| f.id.clone())
                // no such folder: the dialog still opens (to look at); Save
                // then changes nothing
                .unwrap_or_else(|| a.to_owned());
            open_edit_folder(window, cx, state, &id);
            true
        }
        "delete-server" => {
            if let Some(s) = server(cx) {
                open_delete_server(window, cx, state, &s);
            }
            true
        }
        _ => false,
    }
}

fn hex(c: u32) -> Hsla {
    gpui::rgb(c).into()
}

// ============================================================ ServerInfo

/// `ServerInfoModal`: who the server is (banner, icon, name, badges, age),
/// its description, the details, what you can do here, and its roles.
pub struct ServerInfo {
    state: Entity<AppState>,
    server: String,
    doc: zrzur_markdown::Document,
    copied: bool,
}

/// "Server information" for `server`.
pub fn open_server_info(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    server: &str,
) -> Entity<ServerInfo> {
    let description = state
        .read(cx)
        .store
        .servers
        .get(server)
        .and_then(|s| s.description.clone())
        .unwrap_or_default();
    let view = cx.new(|_| ServerInfo {
        state: state.clone(),
        server: server.to_owned(),
        doc: zrzur_markdown::parse(&description),
        copied: false,
    });
    frame::open(window, cx, Size::Md, false, view.clone());
    super::dev_view(cx, &view, ServerInfo::dev);
    view
}

impl ServerInfo {
    /// Development commands: `copy`, `identity`, `settings`, `report`.
    pub fn dev(&mut self, cmd: &str, _arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            "copy" => self.copy_id(cx),
            "identity" => open_identity_from_info(&self.state, &self.server, window, cx),
            "settings" => open_settings_from_info(&self.state, &self.server, window, cx),
            "report" => report_from_info(&self.state, &self.server, window, cx),
            _ => {}
        }
    }

    /// The id to the clipboard; "Copied" for 1.5 s.
    fn copy_id(&mut self, cx: &mut Context<Self>) {
        super::copy(cx, self.server.clone());
        self.copied = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(1500))
                .await;
            let _ = this.update(cx, |this, cx| {
                this.copied = false;
                cx.notify();
            });
        })
        .detach();
    }
}

fn open_identity_from_info(
    state: &Entity<AppState>,
    server: &str,
    window: &mut Window,
    cx: &mut App,
) {
    let Some(me) = state.read(cx).store.me.clone() else {
        return;
    };
    window.close_dialog(cx);
    open_server_identity(window, cx, state, server, &me);
}

fn open_settings_from_info(
    state: &Entity<AppState>,
    server: &str,
    window: &mut Window,
    cx: &mut App,
) {
    window.close_dialog(cx);
    let server = server.to_owned();
    state.update(cx, |s, cx| {
        s.open_settings(
            SettingsTarget::Server {
                server,
                page: "overview".into(),
            },
            cx,
        )
    });
}

fn report_from_info(state: &Entity<AppState>, server: &str, window: &mut Window, cx: &mut App) {
    window.close_dialog(cx);
    hooks::open(
        Dialog::ReportContent {
            kind: "Server",
            id: server.to_owned(),
            message: None,
            label: None,
        },
        window,
        cx,
        state,
    );
}

/// `Value`: 15 semibold.
fn value(p: &crate::theme::Palette, s: impl Into<SharedString>) -> gpui::Div {
    div()
        .text_size(px(15.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(p.fg_primary)
        .child(s.into())
}

impl Render for ServerInfo {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let title = t("Server information").into_owned();
        let s = self.state.read(cx);
        let Some(sv) = s.store.servers.get(&self.server) else {
            return Frame::new("server-info").title(title);
        };

        // ------------------------------------------------ identity
        let banner = sv.banner.as_ref().and_then(|f| file_url(s, f));
        let icon = sv.icon.as_ref().and_then(|f| file_url(s, f));
        let icon_el = div()
            .flex_none()
            .size(px(48.))
            .rounded(px(10.))
            .overflow_hidden()
            .child(match icon {
                Some(u) => img(SharedString::from(u))
                    .size_full()
                    .object_fit(ObjectFit::Cover)
                    .into_any_element(),
                None => div()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(frame::card())
                    .text_color(p.fg_primary)
                    .text_size(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(crate::ui::dir_text::auto_line(initials(&sv.name)))
                    .into_any_element(),
            });
        let mut badge_ids = vec![];
        if sv.flags & 1 != 0 {
            badge_ids.push("server_official");
        }
        if sv.flags & 2 != 0 {
            badge_ids.push("server_verified");
        }
        let badges = hrow().flex_none().gap(px(4.)).children(
            badge_ids
                .into_iter()
                .filter_map(|id| crate::ui::profile::badge_mark(id, 20., "server-info")),
        );
        let created = crate::ui::time::timestamp(
            crate::ui::time::ulid_ms(&sv.id) / 1000,
            zrzur_markdown::TimestampStyle::LongDate,
        );
        let created = format!("{} · {}", t("Created"), created.trim());
        let identity = v_flex()
            .w_full()
            .overflow_hidden()
            .rounded(px(frame::BOX_RADIUS))
            .bg(frame::box_bg())
            .border_1()
            .border_color(frame::box_border())
            .when_some(banner, |d, u| {
                // a strip, not a poster (3:1 across the 400px body)
                d.child(
                    img(SharedString::from(u))
                        .w_full()
                        .h(px(400. / 3.))
                        .object_fit(ObjectFit::Cover),
                )
            })
            .child(
                hrow()
                    .w_full()
                    .min_w_0()
                    .items_center()
                    .gap(px(12.))
                    .p(px(14.))
                    .child(icon_el)
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(6.))
                            .child(
                                hrow()
                                    .items_start()
                                    .justify_between()
                                    .gap(px(12.))
                                    .child(
                                        div()
                                            .min_w_0()
                                            .text_size(px(18.))
                                            .font_weight(FontWeight::BOLD)
                                            .line_height(px(23.4))
                                            .text_color(p.fg_primary)
                                            .child(sv.name.clone()),
                                    )
                                    .child(badges),
                            )
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .line_height(px(18.))
                                    .text_color(p.fg_muted)
                                    .child(created),
                            ),
                    ),
            );

        // ------------------------------------------------ about
        let about = sv
            .description
            .as_deref()
            .is_some_and(|d| !d.trim().is_empty())
            .then(|| {
                let ctx = crate::ui::markdown::Ctx {
                    store: &s.store,
                    server: Some(&self.server),
                    p: &p,
                    key: "server-info",
                };
                parts::section(t("About").into_owned())
                    .child(
                        div()
                            .w_full()
                            .min_w_0()
                            .px(px(14.))
                            .py(px(12.))
                            .child(crate::ui::markdown::render(&ctx, &self.doc)),
                    )
                    .render(&p)
            });

        // ------------------------------------------------ details
        let visible = sv
            .channels
            .iter()
            .filter(|c| perms::can(&s.store, c, Permission::ViewChannel))
            .count();
        let owner = s
            .store
            .users
            .get(&sv.owner)
            .map(|u| u.display_name.clone().unwrap_or_else(|| u.username.clone()))
            .unwrap_or_else(|| sv.owner.clone());
        let short = if self.copied {
            t("Copied").into_owned()
        } else {
            let chars: Vec<char> = sv.id.chars().collect();
            let head: String = chars.iter().take(6).collect();
            let tail: String = chars[chars.len().saturating_sub(6)..].iter().collect();
            format!("{head}…{tail}")
        };
        let hover_fg = p.fg_primary;
        let copy_btn = hrow()
            .id("server-id-copy")
            .items_center()
            .gap(px(8.))
            .min_h(px(32.))
            .px(px(8.))
            .rounded(px(8.))
            .cursor_pointer()
            .text_size(px(13.))
            .text_color(p.fg_secondary)
            .hover(move |d| d.bg(crate::ui::frame::tok::current().nav_hover).text_color(hover_fg))
            .on_click(cx.listener(|this, _, _, cx| this.copy_id(cx)))
            .child(div().child(short))
            .child(Icon::new(if self.copied { L::Check } else { L::Copy }).size(px(16.)));
        let mut details = parts::section(t("Server details").into_owned())
            .row(
                parts::row("si-members", t("Members (approximate)").into_owned())
                    .icon(L::Users)
                    .control(value(&p, sv.approximate_member_count.to_string())),
            )
            .row(
                parts::row("si-channels", t("Channels visible to you").into_owned())
                    .icon(L::List)
                    .control(value(&p, visible.to_string())),
            )
            .row(
                parts::row("si-owner", t("Server owner").into_owned())
                    .icon(L::Users)
                    .control(value(&p, owner)),
            )
            .row(
                parts::row("si-id", t("Server ID").into_owned())
                    .icon(L::IdCard)
                    .control(copy_btn),
            );
        if sv.nsfw {
            details = details.row(
                parts::row("si-mature", t("Age-restricted server").into_owned()).icon(L::Info),
            );
        }

        // ------------------------------------------------ actions
        let me = s.store.me.clone().unwrap_or_default();
        let is_member = s.store.member(&self.server, &me).is_some();
        let sp = perms::server_permissions(&s.store, &self.server);
        let can_settings = [
            Permission::ManageServer,
            Permission::ManageCustomisation,
            Permission::ManageRole,
            Permission::ManagePermissions,
        ]
        .into_iter()
        .any(|x| perms::has(sp, x));
        let mut actions = parts::untitled();
        if is_member {
            let (st, sid) = (self.state.clone(), self.server.clone());
            actions = actions.row(
                parts::row("si-identity", t("Edit identity").into_owned())
                    .icon(L::UserPen)
                    .navigational()
                    .on_click(move |window, cx| open_identity_from_info(&st, &sid, window, cx)),
            );
        }
        if can_settings {
            let (st, sid) = (self.state.clone(), self.server.clone());
            actions = actions.row(
                parts::row("si-settings", t("Server settings").into_owned())
                    .icon(L::Settings)
                    .navigational()
                    .on_click(move |window, cx| open_settings_from_info(&st, &sid, window, cx)),
            );
        }
        let (st, sid) = (self.state.clone(), self.server.clone());
        actions = actions.row(
            parts::row("si-report", t("Report server").into_owned())
                .icon(L::Flag)
                .danger(true)
                .navigational()
                .on_click(move |window, cx| report_from_info(&st, &sid, window, cx)),
        );

        // ------------------------------------------------ roles
        let mut roles: Vec<&v0::Role> = sv.roles.values().collect();
        roles.sort_by_key(|r| r.rank);
        let roles_sec = (!roles.is_empty()).then(|| {
            let border = parts::border_subtle();
            let pills =
                hrow()
                    .w_full()
                    .flex_wrap()
                    .gap(px(6.))
                    .p(px(12.))
                    .children(roles.iter().map(|r| {
                        let dot = r
                            .colour
                            .as_deref()
                            .and_then(crate::ui::chat::css_colour)
                            .unwrap_or(p.fg_muted);
                        hrow()
                            .max_w_full()
                            .items_center()
                            .gap(px(6.))
                            .px(px(8.))
                            .py(px(4.))
                            .rounded(px(8.))
                            .border_1()
                            .border_color(border)
                            .text_size(px(13.))
                            .line_height(px(18.))
                            .text_color(p.fg_primary)
                            .child(div().flex_none().size(px(8.)).rounded_full().bg(dot))
                            .child(div().min_w_0().child(r.name.clone()))
                    }));
            parts::section(t("Roles").into_owned())
                .child(pills)
                .render(&p)
        });

        Frame::new("server-info").title(title).child(
            v_flex()
                .w_full()
                .gap(px(15.))
                .child(identity)
                .children(about)
                .child(details.render(&p))
                .child(actions.render(&p))
                .children(roles_sec),
        )
    }
}

// ======================================================== ServerIdentity

/// The avatar field: the stored picture (or none), or a file from disk.
#[derive(Clone, PartialEq)]
enum Pic {
    Stored(Option<String>),
    Picked(PathBuf),
}

/// `ServerIdentityModal`: your own avatar, nickname and pronouns in one
/// server (and the linked roles you can take), or, for a moderator, only
/// someone else's nickname.
pub struct ServerIdentity {
    state: Entity<AppState>,
    server: String,
    user: String,
    is_self: bool,
    nickname: Entity<InputState>,
    pronouns: Entity<InputState>,
    stored_nickname: String,
    stored_pronouns: String,
    avatar: Pic,
    stored_avatar: Pic,
    saving: bool,
    error: Option<String>,
    // MemberLinkedRoles
    linked: Vec<(String, String)>,
    have: Vec<String>,
    linked_busy: Option<String>,
    linked_failed: Option<String>,
}

/// "Change identity on <server>" (yourself) or "Change <name>'s nickname".
pub fn open_server_identity(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    server: &str,
    user: &str,
) -> Entity<ServerIdentity> {
    let view = cx.new(|cx| ServerIdentity::new(state.clone(), server, user, window, cx));
    frame::open(window, cx, Size::Md, false, view.clone());
    view.update(cx, |v, cx| v.load_linked(window, cx));
    super::dev_view(cx, &view, ServerIdentity::dev);
    view
}

/// `LINKED_SERVICE_NAMES`: proper names, the same in every language.
fn service_name(service: &str) -> String {
    match service {
        "steam" => "Steam",
        "twitch" => "Twitch",
        "github" => "GitHub",
        "battlenet" => "Battle.net",
        "spotify" => "Spotify",
        "xbox" => "Xbox",
        "playstation" => "PlayStation",
        "bluesky" => "Bluesky",
        other => other,
    }
    .to_owned()
}

impl ServerIdentity {
    fn new(
        state: Entity<AppState>,
        server: &str,
        user: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let s = state.read(cx);
        let is_self = s.store.me.as_deref() == Some(user);
        let member = s.store.member(server, user);
        let u = s.store.user(user);
        let nick = member.and_then(|m| m.nickname.clone()).unwrap_or_default();
        let pron = member.and_then(|m| m.pronouns.clone()).unwrap_or_default();
        let avatar = Pic::Stored(
            member
                .and_then(|m| m.avatar.as_ref())
                .and_then(|f| file_url(s, f)),
        );
        let have = member.map(|m| m.roles.clone()).unwrap_or_default();
        let nick_ph = u.and_then(|u| u.display_name.clone()).unwrap_or_default();
        let pron_ph = u
            .and_then(|u| u.pronouns.clone())
            .unwrap_or_else(|| t("e.g. they/them").into_owned());
        let (n0, p0) = (nick.clone(), pron.clone());
        let nickname = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(nick_ph)
                .default_value(n0)
        });
        let pronouns = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(pron_ph)
                .default_value(p0)
        });
        cx.observe(&nickname, |_, _, cx| cx.notify()).detach();
        cx.observe(&pronouns, |_, _, cx| cx.notify()).detach();
        Self {
            state,
            server: server.to_owned(),
            user: user.to_owned(),
            is_self,
            nickname,
            pronouns,
            stored_nickname: nick,
            stored_pronouns: pron,
            avatar: avatar.clone(),
            stored_avatar: avatar,
            saving: false,
            error: None,
            linked: vec![],
            have,
            linked_busy: None,
            linked_failed: None,
        }
    }

    /// Development commands: `nick <text>`, `pronouns <text>`, `remove`
    /// (the server avatar), `take <role>`, `ok`.
    pub fn dev(&mut self, cmd: &str, arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            "nick" => self
                .nickname
                .update(cx, |s, cx| s.set_value(arg.to_owned(), window, cx)),
            "pronouns" => self
                .pronouns
                .update(cx, |s, cx| s.set_value(arg.to_owned(), window, cx)),
            "remove" => self.avatar = Pic::Stored(None),
            "take" => self.toggle_linked(arg.to_owned(), window, cx),
            "ok" => self.save(window, cx),
            _ => {}
        }
        cx.notify();
    }

    /// `linkedRolesApi.list` (only for yourself).
    fn load_linked(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_self {
            return;
        }
        let server = self.server.clone();
        call(
            &self.state,
            window,
            cx,
            move |api| async move { api.server_linked_roles(&server).await },
            |this: &mut Self, r: Result<Value, String>, _, cx| {
                if let Ok(Value::Array(list)) = r {
                    this.linked = list
                        .iter()
                        .filter_map(|v| {
                            Some((
                                v.get("role")?.as_str()?.to_owned(),
                                v.get("service")?.as_str()?.to_owned(),
                            ))
                        })
                        .collect();
                    cx.notify();
                }
            },
        );
    }

    /// `toggle(linked)`: take or drop a linked role.
    fn toggle_linked(&mut self, role: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.linked_busy.is_some() {
            return;
        }
        let has = self.have.contains(&role);
        self.linked_busy = Some(role.clone());
        self.linked_failed = None;
        cx.notify();
        let server = self.server.clone();
        let r2 = role.clone();
        call(
            &self.state,
            window,
            cx,
            move |api| async move {
                if has {
                    api.unclaim_linked_role(&server, &r2).await
                } else {
                    api.claim_linked_role(&server, &r2).await
                }
            },
            move |this: &mut Self, r: Result<(), String>, _, cx| {
                this.linked_busy = None;
                match r {
                    Ok(()) if has => this.have.retain(|x| *x != role),
                    Ok(()) => this.have.push(role),
                    Err(_) => this.linked_failed = Some(role),
                }
                cx.notify();
            },
        );
    }

    fn values(&self, cx: &App) -> (String, String) {
        (
            self.nickname.read(cx).value().to_string(),
            self.pronouns.read(cx).value().to_string(),
        )
    }

    /// `Form2.canSubmit`: valid (within the limits) and not saving.
    fn can_submit(&self, cx: &App) -> bool {
        let (n, pr) = self.values(cx);
        !self.saving && n.chars().count() <= 32 && pr.chars().count() <= 24
    }

    fn pick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(t("Change server avatar").into_owned().into()),
        });
        let max = crate::ui::settings::server::layout::upload_limit(self.state.read(cx), "avatars");
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(path) = paths.into_iter().next()
            {
                // `cropProcess`: square, round mask, "Crop avatar"
                let weak = this.clone();
                let _ = this.update_in(cx, |_, window, cx| {
                    let options = crate::ui::modals::crop::CropOptions::avatar().max_size(max);
                    crate::ui::modals::crop::crop_then(path, options, window, cx, move |path, _, cx| {
                        let _ = weak.update(cx, |this, cx| {
                            this.avatar = Pic::Picked(path);
                            cx.notify();
                        });
                    });
                });
            }
        })
        .detach();
    }

    /// `onSubmit()`: only what changed; an emptied field goes in `remove`,
    /// a picked avatar is uploaded first.
    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_submit(cx) {
            return;
        }
        let (n, pr) = self.values(cx);
        let mut body = json!({});
        let mut remove: Vec<&str> = vec![];
        if n != self.stored_nickname {
            let n = n.trim();
            if n.is_empty() {
                remove.push("Nickname");
            } else {
                body["nickname"] = n.into();
            }
        }
        let mut upload: Option<PathBuf> = None;
        if self.avatar != self.stored_avatar {
            match &self.avatar {
                Pic::Stored(None) => remove.push("Avatar"),
                Pic::Picked(p) => upload = Some(p.clone()),
                Pic::Stored(Some(_)) => {}
            }
        }
        if pr != self.stored_pronouns {
            let pr = pr.trim();
            if pr.is_empty() {
                remove.push("Pronouns");
            } else {
                body["pronouns"] = pr.into();
            }
        }
        body["remove"] = json!(remove);
        let base = self
            .state
            .read(cx)
            .config
            .as_ref()
            .and_then(|c| c.files_url())
            .unwrap_or_default();
        let (server, user) = (self.server.clone(), self.user.clone());
        self.saving = true;
        self.error = None;
        cx.notify();
        call(
            &self.state,
            window,
            cx,
            move |api| async move {
                let mut body = body;
                if let Some(path) = upload {
                    let bytes = std::fs::read(&path)
                        .map_err(|e| zrzur_core::ApiError::Decode(e.to_string()))?;
                    let filename = path
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| "avatar.png".into());
                    let mime = crate::ui::settings::server::role_editor::mime_of(&filename);
                    let file = api
                        .upload(&base, "avatars", &filename, &bytes, mime)
                        .await?;
                    body["avatar"] = file.into();
                }
                let data: v0::DataMemberEdit = serde_json::from_value(body)
                    .map_err(|e| zrzur_core::ApiError::Decode(e.to_string()))?;
                api.edit_member(&server, &user, &data).await
            },
            |this: &mut Self, r, window, cx| {
                this.saving = false;
                match r {
                    Ok(member) => {
                        this.state.update(cx, |s, cx| {
                            s.store
                                .members
                                .insert((member.id.server.clone(), member.id.user.clone()), member);
                            cx.notify();
                        });
                        window.close_dialog(cx);
                    }
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }

    /// `AvatarPicker` (a 72px round `Form2.FileInput`): the picture in use;
    /// with no server avatar the main one, the upload mark only on hover.
    fn picker(&self, cx: &mut Context<Self>) -> AnyElement {
        let p = colors(cx);
        let s = self.state.read(cx);
        let (picture, empty) = match &self.avatar {
            Pic::Stored(Some(u)) => (Some(img(SharedString::from(u.clone()))), false),
            Pic::Picked(path) => (Some(img(path.clone())), false),
            Pic::Stored(None) => (
                user_avatar(s, &self.user, None).map(|u| img(SharedString::from(u))),
                true,
            ),
        };
        let muted = p.fg_muted;
        let shade: Hsla = gpui::rgba(0x080A0E80).into();
        div()
            .id("identity-avatar")
            .group("identity-avatar")
            .relative()
            .flex_none()
            .size(px(72.))
            .rounded_full()
            .overflow_hidden()
            .border_1()
            .border_color(parts::border_subtle())
            .bg(p.bg_input)
            .cursor_pointer()
            .on_click(cx.listener(|this, _, window, cx| this.pick(window, cx)))
            .when_some(picture, |d, pic| {
                d.child(pic.size_full().rounded_full().object_fit(ObjectFit::Cover))
            })
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .opacity(0.)
                    .group_hover("identity-avatar", |d| d.opacity(1.))
                    .when(!empty, |d| d.bg(shade).text_color(gpui::white()))
                    .when(empty, |d| d.text_color(muted))
                    .child(Icon::new(L::Upload).size(px(20.))),
            )
            .into_any_element()
    }

    /// `MemberLinkedRoles`: the linked roles of the server you can take.
    fn linked_roles(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let p = colors(cx);
        let list: Vec<(String, String, String)> = {
            let s = self.state.read(cx);
            let roles = &s.store.servers.get(&self.server)?.roles;
            self.linked
                .iter()
                .filter_map(|(role, service)| {
                    roles
                        .get(role)
                        .map(|r| (role.clone(), r.name.clone(), service.clone()))
                })
                .collect()
        };
        if list.is_empty() {
            return None;
        }
        let mut items: Vec<AnyElement> = vec![];
        for (role, name, service) in list {
            let svc = service_name(&service);
            let small = if self.linked_failed.as_deref() == Some(role.as_str()) {
                tf(
                    "Link your {0} account first in Settings, Connections.",
                    &[arg(svc)],
                )
            } else {
                tf("Needs a linked {0} account", &[arg(svc)])
            };
            let has = self.have.contains(&role);
            let busy = self.linked_busy.as_deref() == Some(role.as_str());
            let label = if has { t("Drop") } else { t("Take") }.into_owned();
            let btn = parts::button(
                &p,
                SharedString::from(format!("linked-{role}")),
                label,
                if has {
                    Variant::Outlined
                } else {
                    Variant::Filled
                },
            );
            let btn =
                if busy {
                    btn.opacity(0.5).cursor_default()
                } else {
                    let r = role.clone();
                    btn.on_click(cx.listener(move |this, _, window, cx| {
                        this.toggle_linked(r.clone(), window, cx)
                    }))
                };
            items.push(
                hrow()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .child(
                        v_flex()
                            .min_w_0()
                            .text_size(px(14.))
                            .child(div().child(name))
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(p.fg_secondary)
                                    .child(small),
                            ),
                    )
                    .child(btn)
                    .into_any_element(),
            );
        }
        Some(
            v_flex()
                .w_full()
                .px(px(16.))
                .py(px(12.))
                .gap(px(10.))
                .rounded(px(frame::BOX_RADIUS))
                .border_1()
                .border_color(frame::box_border())
                .text_color(p.fg_primary)
                .child(
                    div()
                        .text_size(px(12.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.fg_secondary)
                        .child(t("Linked roles").into_owned()),
                )
                .children(items)
                .into_any_element(),
        )
    }
}

impl Render for ServerIdentity {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let (title, description, other_name, other_avatar, limit) = {
            let s = self.state.read(cx);
            let server_name = s
                .store
                .servers
                .get(&self.server)
                .map(|v| v.name.clone())
                .unwrap_or_default();
            let member = s.store.member(&self.server, &self.user);
            let u = s.store.user(&self.user);
            let user_name = u
                .map(|u| u.display_name.clone().unwrap_or_else(|| u.username.clone()))
                .unwrap_or_default();
            let title = if self.is_self {
                let ui = if crate::ui::is_rtl() {
                    zrzur_bidi::Direction::Rtl
                } else {
                    zrzur_bidi::Direction::Ltr
                };
                tf(
                    "Change identity on {0}",
                    &[arg(zrzur_bidi::isolate(&server_name, ui).into_owned())],
                )
            } else {
                let who = member
                    .and_then(|m| m.nickname.clone())
                    .unwrap_or_else(|| user_name.clone());
                tf("Change {0}'s nickname", &[arg(who)])
            };
            let description = if self.is_self {
                t("Server only. Empty fields use your main profile.").into_owned()
            } else {
                tf("Only shown on {0}.", &[arg(server_name)])
            };
            let other_avatar = user_avatar(s, &self.user, Some(&self.server));
            let limit = layout::human_size(layout::upload_limit(s, "avatars"));
            (title, description, user_name, other_avatar, limit)
        };
        let weak = cx.weak_entity();
        let save = move |window: &mut Window, cx: &mut App| {
            weak.update(cx, |this, cx| this.save(window, cx)).ok();
        };

        // ------------------------------------------------ picture box
        let has_avatar = !matches!(self.avatar, Pic::Stored(None));
        let strong = |s: String| {
            div()
                .text_size(px(13.))
                .line_height(px(18.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(p.fg_primary)
                .truncate()
                .child(s)
        };
        let hint = if self.is_self {
            v_flex()
                .flex_1()
                .min_w(px(140.))
                .gap(px(2.))
                .child(strong(
                    if has_avatar {
                        t("Server avatar")
                    } else {
                        t("Using your main avatar")
                    }
                    .into_owned(),
                ))
                .child(
                    div()
                        .text_size(px(12.))
                        .line_height(px(18.))
                        .text_color(p.fg_muted)
                        .child(crate::ui::dir_text::says_line(tf("Up to {0}", &[arg(limit)]))),
                )
        } else {
            v_flex()
                .flex_1()
                .min_w(px(140.))
                .gap(px(2.))
                .child(strong(other_name))
        };
        let picture = if self.is_self {
            self.picker(cx)
        } else {
            avatar(other_avatar, 72., &p, None)
        };
        let picture_actions = if self.is_self {
            let remove = has_avatar.then(|| {
                parts::icon_button(
                    &p,
                    "identity-remove",
                    L::Trash,
                    t("Remove").into_owned(),
                    Variant::Text,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.avatar = Pic::Stored(None);
                    cx.notify();
                }))
            });
            Some(
                hrow()
                    .flex_none()
                    .items_center()
                    .gap(px(4.))
                    .child(
                        parts::button(
                            &p,
                            "identity-change",
                            t("Change").into_owned(),
                            Variant::Tonal,
                        )
                        .on_click(cx.listener(|this, _, window, cx| this.pick(window, cx))),
                    )
                    .children(remove),
            )
        } else {
            None
        };
        let picture_box = hrow()
            .w_full()
            .flex_wrap()
            .items_center()
            .gap_x(px(16.))
            .gap_y(px(14.))
            .px(px(16.))
            .py(px(14.))
            .rounded(px(frame::BOX_RADIUS))
            .border_1()
            .border_color(frame::box_border())
            .bg(frame::box_bg())
            .child(picture)
            .child(hint)
            .children(picture_actions);

        // ------------------------------------------------ names
        let nick = kit::field("identity-nickname", &self.nickname)
            .label(t("Nickname").into_owned())
            .counter(32)
            .render(window, cx);
        let pron = self.is_self.then(|| {
            kit::field("identity-pronouns", &self.pronouns)
                .label(t("Pronouns").into_owned())
                .counter(24)
                .render(window, cx)
        });
        let fields = hrow()
            .w_full()
            .items_start()
            .gap(px(16.))
            .child(div().flex_1().min_w_0().child(nick))
            .children(pron.map(|e| div().flex_1().min_w_0().child(e)));
        let linked = if self.is_self {
            self.linked_roles(cx)
        } else {
            None
        };

        let can = self.can_submit(cx);
        Frame::new("server-identity")
            .title(title)
            .description(description)
            .error(self.error.clone())
            .action(Action::cancel())
            .action(
                Action::new(t("Save").into_owned())
                    .loading(self.saving)
                    .disabled(!can)
                    .on_click(save),
            )
            .child(
                v_flex()
                    .w_full()
                    .min_w_0()
                    .gap(px(20.))
                    .child(picture_box)
                    .child(fields)
                    .children(linked),
            )
    }
}

// ====================================================== EditServerFolder

/// `COLOUR_PALETTE`: three rows of eleven.
const PALETTE: [[&str; 11]; 3] = [
    [
        "#fca5a5", "#fdba74", "#fcd34d", "#86efac", "#6ee7b7", "#67e8f9", "#93c5fd", "#c4b5fd",
        "#f0abfc", "#f9a8d4", "#cbd5e1",
    ],
    [
        "#ef4444", "#f97316", "#eab308", "#22c55e", "#10b981", "#06b6d4", "#3b82f6", "#8b5cf6",
        "#d946ef", "#ec4899", "#64748b",
    ],
    [
        "#991b1b", "#9a3412", "#854d0e", "#166534", "#065f46", "#155e75", "#1e40af", "#5b21b6",
        "#86198f", "#9d174d", "#334155",
    ],
];

/// `EditServerFolderModal`: a rail folder's name and colour (the synced
/// `server-folders` store, through `prefs::edit_folder`).
pub struct EditServerFolder {
    state: Entity<AppState>,
    folder: String,
    name: Entity<InputState>,
    colour: Option<String>,
}

/// "Edit folder" for the folder `folder`.
pub fn open_edit_folder(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    folder: &str,
) -> Entity<EditServerFolder> {
    let f = prefs::folders(cx).into_iter().find(|f| f.id == folder);
    let (name, colour) = f.map(|f| (f.name, f.colour)).unwrap_or_default();
    let view = cx.new(|cx| {
        let input = cx.new(|cx| InputState::new(window, cx).default_value(name));
        cx.observe(&input, |_, _, cx| cx.notify()).detach();
        EditServerFolder {
            state: state.clone(),
            folder: folder.to_owned(),
            name: input,
            colour,
        }
    });
    frame::open(window, cx, Size::Md, false, view.clone());
    super::dev_view(cx, &view, EditServerFolder::dev);
    view
}

impl EditServerFolder {
    /// Development commands: `type <name>`, `colour <#hex|none>`, `ok`.
    pub fn dev(&mut self, cmd: &str, arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            "type" => self
                .name
                .update(cx, |s, cx| s.set_value(arg.to_owned(), window, cx)),
            "colour" => self.colour = (arg != "none" && !arg.is_empty()).then(|| arg.to_owned()),
            "ok" => self.save(window, cx),
            _ => {}
        }
        cx.notify();
    }

    /// `onSubmit()`: `editFolder(id, { name, colour })` (no colour clears it).
    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.name.read(cx).value().to_string();
        if !prefs::folders(cx).iter().any(|f| f.id == self.folder) {
            window.close_dialog(cx);
            return;
        }
        prefs::edit_folder(
            &self.state,
            &self.folder,
            Some(name),
            Some(self.colour.clone()),
            cx,
        );
        window.close_dialog(cx);
    }

    /// "Custom colour": the browser's colour input is a small dialog here.
    fn custom_colour(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let page = cx.entity().downgrade();
        let current = self.colour.clone().unwrap_or_default();
        let dialog = layout::confirm_input(
            window,
            cx,
            t("Custom colour").into_owned(),
            String::new(),
            t("Custom colour").into_owned(),
            "#ffffff",
            None,
            t("Save").into_owned(),
            false,
            |s| crate::ui::chat::css_colour(s.trim()).is_some(),
            move |dialog, window, cx| {
                let value = dialog.read(cx).value(cx);
                let _ = page.update(cx, |this, cx| {
                    this.colour = Some(value.trim().to_owned());
                    cx.notify();
                });
                window.close_dialog(cx);
            },
        );
        if !current.is_empty() {
            dialog.update(cx, |d, cx| d.set_value(current, window, cx));
        }
    }

    /// `ColourPicker`: the label, the palette, "Custom colour" and "Default".
    fn picker(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let current = self.colour.as_ref().map(|c| c.to_lowercase());
        let custom = current
            .as_ref()
            .is_some_and(|c| !PALETTE.iter().flatten().any(|x| x == c));
        // `repeat(11, minmax(0, 36px))` with gap 4 in the 400px body
        let swatch = ((Size::Md.width() - 40. - 10. * 4.) / 11.).min(36.);
        let mut grid = v_flex().gap(px(4.));
        for line in PALETTE {
            let mut r = hrow().gap(px(4.));
            for colour in line {
                let selected = current.as_deref() == Some(colour);
                let hsla = crate::ui::chat::css_colour(colour).unwrap_or(p.fg_muted);
                r = r.child(
                    div()
                        .id(SharedString::from(format!("folder-swatch-{colour}")))
                        .size(px(swatch))
                        .rounded(if selected { px(10.) } else { px(swatch / 2.) })
                        .bg(hsla)
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.colour = Some(colour.to_owned());
                            cx.notify();
                        })),
                );
            }
            grid = grid.child(r);
        }
        let colour_hsla = self.colour.as_deref().and_then(crate::ui::chat::css_colour);
        let custom_btn = parts::button(
            &p,
            "folder-colour-custom",
            "",
            if custom {
                Variant::Tonal
            } else {
                Variant::Outlined
            },
        )
        .flex_1()
        .child(if custom {
            div()
                .size(px(18.))
                .rounded_full()
                .bg(colour_hsla.unwrap_or(p.fg_muted))
                .into_any_element()
        } else {
            Icon::new(L::Palette).size(px(20.)).into_any_element()
        })
        .child(t("Custom colour").into_owned())
        .on_click(cx.listener(|this, _, window, cx| this.custom_colour(window, cx)));
        let none = parts::button(
            &p,
            "folder-colour-default",
            "",
            if self.colour.is_none() {
                Variant::Tonal
            } else {
                Variant::Outlined
            },
        )
        .flex_1()
        .child(
            div()
                .size(px(18.))
                .rounded_full()
                .border_2()
                .border_color(p.fg_secondary),
        )
        .child(t("Default").into_owned())
        .on_click(cx.listener(|this, _, _, cx| {
            this.colour = None;
            cx.notify();
        }));
        v_flex()
            .w_full()
            .gap(px(8.))
            .child(
                div()
                    .text_size(px(12.))
                    .line_height(px(16.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(p.fg_secondary)
                    .child(t("Folder colour").into_owned()),
            )
            .child(grid)
            .child(hrow().w_full().gap(px(4.)).child(custom_btn).child(none))
    }
}

impl Render for EditServerFolder {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let weak = cx.weak_entity();
        let save = move |window: &mut Window, cx: &mut App| {
            weak.update(cx, |this, cx| this.save(window, cx)).ok();
        };
        let name = frame::text_field(
            window,
            cx,
            Some(t("Name").into_owned().into()),
            &self.name,
            None,
        );
        let picker = self.picker(cx);
        Frame::new("edit-server-folder")
            .title(t("Edit folder").into_owned())
            .action(Action::cancel())
            .action(Action::new(t("Save").into_owned()).on_click(save))
            .child(frame::column().child(name).child(picker))
    }
}

// ========================================================== DeleteServer

/// `DeleteServerModal`: "Delete <name>?", then the MFA ticket flow; the
/// server is deleted only with a ticket.
pub struct DeleteServer {
    state: Entity<AppState>,
    server: String,
    name: String,
    busy: bool,
    error: Option<String>,
}

/// "Delete <server>?" for a server you own.
pub fn open_delete_server(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    server: &str,
) -> Entity<DeleteServer> {
    let name = state
        .read(cx)
        .store
        .servers
        .get(server)
        .map(|v| v.name.clone())
        .unwrap_or_default();
    let view = cx.new(|_| DeleteServer {
        state: state.clone(),
        server: server.to_owned(),
        name,
        busy: false,
        error: None,
    });
    frame::open(window, cx, Size::Sm, false, view.clone());
    super::dev_view(cx, &view, DeleteServer::dev);
    view
}

impl DeleteServer {
    /// Development command: `ok` (opens the MFA step; nothing is deleted
    /// without a ticket).
    pub fn dev(&mut self, cmd: &str, _arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        if cmd == "ok" {
            self.run(window, cx);
        }
    }

    /// `deleteServer.mutateAsync()`: the ticket first; no ticket leaves the
    /// server untouched (and the dialog closes, as the web's does).
    fn run(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.error = None;
        cx.notify();
        let weak = cx.weak_entity();
        super::account::open_mfa_flow(
            window,
            cx,
            &self.state,
            move |ticket: Option<String>, window, cx| {
                let _ = weak.update(cx, |this, cx| this.with_ticket(ticket, window, cx));
            },
        );
    }

    fn with_ticket(&mut self, ticket: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ticket) = ticket else {
            self.busy = false;
            window.close_dialog(cx);
            return;
        };
        let id = self.server.clone();
        call(
            &self.state,
            window,
            cx,
            move |api| async move { api.delete_server(&id, &ticket).await },
            |this: &mut Self, r, window, cx| {
                this.busy = false;
                match r {
                    Ok(()) => window.close_dialog(cx),
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }
}

impl Render for DeleteServer {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let weak = cx.weak_entity();
        let run = move |window: &mut Window, cx: &mut App| {
            weak.update(cx, |this, cx| this.run(window, cx)).ok();
        };
        Frame::new("delete-server")
            .danger()
            .title(tf("Delete {0}?", &[arg(self.name.clone())]))
            .disabled(self.busy)
            .error(self.error.clone())
            .action(Action::cancel())
            .action(
                Action::new(t("Delete").into_owned())
                    .icon(L::Trash)
                    .variant(ActionVariant::Destructive)
                    .loading(self.busy)
                    .on_click(run),
            )
            .child(frame::text(
                t("Once it's deleted, there's no going back.").into_owned(),
            ))
    }
}

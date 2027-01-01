//! A channel's permissions, ported from the web's
//! `channel/permissions/ChannelPermissionsOverview.tsx` (who can see it,
//! the category it follows, @everyone, role and member overrides),
//! `ChannelVisibility.tsx`, `VisibilityPeople.tsx` (with the
//! `MemberPicker` of `src/interface/events`), and the pages that edit one
//! override set with [`PermEditor`] (`ChannelPermissionsEditor`).

use std::collections::HashSet;
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    AnyElement, AppContext, Context, Entity, FontWeight, InteractiveElement, IntoElement,
    ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Subscription,
    WeakEntity, Window, div, prelude::FluentBuilder, px,
};
use gpui_component::{
    input::{InputEvent, InputState},
    v_flex,
};
use gpui_kit_assets::IconName as L;
use serde_json::json;
use zrzur_core::models as v0;
use zrzur_i18n::t;

use super::super::layout::{self, back_link, bits, element_row, page_stack};
use super::super::permissions::{self, PermEditor, Target};
use super::visibility::{self, Overrides, Pair, Words, pair_of};
use super::{count_bits, go, ordered_roles, role_dot, role_title, server_of};
use crate::state::AppState;
use crate::ui::avatar::{avatar, user_avatar};
use crate::ui::settings::parts::{self, Variant, hrow, row, text};
use crate::ui::{api_call, arg, colors, tf};

/// "Grants {0} permissions and denies {1} permissions".
pub fn grants(v: Pair) -> String {
    tf(
        "Grants {0} permissions and denies {1} permissions",
        &[
            (count_bits(v.0) as i64).into(),
            (count_bits(v.1) as i64).into(),
        ],
    )
}

/// One override set of a channel, a group or a category, on its own page
/// (`ChannelPermissionsEditor`), with the way back to the list.
pub struct PermPage {
    state: Entity<AppState>,
    /// The channel (or category) whose settings these are.
    owner: String,
    perms: PermEditor,
    sub_page: bool,
}

impl PermPage {
    pub fn new(
        state: Entity<AppState>,
        owner: String,
        target: Target,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let sub_page = !matches!(target, Target::Group { .. });
        let perms = PermEditor::new(target, state.read(cx));
        cx.observe(&state, |this: &mut Self, _, cx| {
            let s = this.state.read(cx);
            this.perms.sync(s);
            cx.notify();
        })
        .detach();
        Self {
            state,
            owner,
            perms,
            sub_page,
        }
    }
}

impl Render for PermPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let info = self.perms.info(self.state.read(cx));
        let editor = self.perms.render(
            &p,
            info,
            "channel-perms",
            |v: &mut Self| &mut v.perms,
            false,
            true,
            None,
            |this, _, cx| {
                let state = this.state.clone();
                permissions::save(&state, |v: &mut Self| &mut v.perms, this, cx)
            },
            |this, _, cx| {
                this.perms.reset();
                cx.notify();
            },
            cx,
        );
        let (state, owner) = (self.state.clone(), self.owner.clone());
        page_stack()
            .when(self.sub_page, |d| {
                d.child(back_link(
                    &p,
                    "perm-back",
                    t("Permissions").into_owned(),
                    move |_, cx| go(&state, &owner, "permissions", cx),
                ))
            })
            .child(editor)
    }
}

/// A person in the People list: id, name, picture.
struct Person {
    id: String,
    name: String,
    avatar: Option<String>,
}

/// `ChannelPermissionsOverview` with `ChannelVisibility` and
/// `VisibilityPeople`.
pub struct ChannelPermissionsPage {
    state: Entity<AppState>,
    channel: String,
    vis_busy: bool,
    vis_error: Option<String>,
    people_busy: Option<String>,
    people_error: Option<String>,
    picking: bool,
    /// (lane features) the picker adds a member override instead
    pick_override: bool,
    search: Entity<InputState>,
    found: Vec<(String, String, String, Option<String>)>,
    searching: bool,
    search_failed: bool,
    asked_search: u64,
    /// people asked for once (names and pictures not loaded yet)
    asked: HashSet<String>,
    /// people the server no longer has as members
    gone: HashSet<String>,
    _subs: Vec<Subscription>,
}

impl ChannelPermissionsPage {
    pub fn new(
        state: Entity<AppState>,
        channel: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search = cx.new(|cx| {
            InputState::new(window, cx).placeholder(t("Type a name or username").into_owned())
        });
        let mut subs = vec![
            cx.subscribe(&search, |this: &mut Self, _, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Change) {
                    this.run_search(cx);
                }
            }),
        ];
        subs.push(cx.observe(&state, |this: &mut Self, _, cx| {
            this.load_people(cx);
            cx.notify();
        }));
        // debug: `chperm-private on|off`, `chperm-role <role> see|hide`,
        // `chperm-sync`, `chperm-add <user>`, `chperm-remove <user>`, `chperm-pick`
        subs.push(cx.subscribe_in(
            &state,
            window,
            |this: &mut Self, _, ev: &crate::state::StateEvent, window, cx| {
                if let crate::state::StateEvent::Dev(cmd) = ev {
                    let mut args = cmd.arg.split_whitespace();
                    match cmd.name.as_str() {
                        "chperm-private" => {
                            let on = args.next() != Some("off");
                            let o =
                                visibility::channel_overrides(this.state.read(cx), &this.channel);
                            this.set_visibility(
                                "default".into(),
                                visibility::everyone_override(o.everyone, on),
                                cx,
                            );
                        }
                        "chperm-role" => {
                            if let (Some(role), Some(how)) = (args.next(), args.next()) {
                                let s = this.state.read(cx);
                                let server = server_of(s, &this.channel).unwrap_or_default();
                                let o = visibility::channel_overrides(s, &this.channel);
                                if let Some(r) =
                                    s.store.servers.get(&server).and_then(|v| v.roles.get(role))
                                {
                                    let next = visibility::role_override(
                                        visibility::server_default(s, &server),
                                        o.everyone,
                                        pair_of(r.permissions.a, r.permissions.d),
                                        o.roles.get(role).copied(),
                                        how == "see",
                                    );
                                    this.set_visibility(role.to_owned(), next, cx);
                                }
                            }
                        }
                        "chperm-sync" => this.open_sync(window, cx),
                        // (lane features) `chperm-search <name>`: the member
                        // override picker searching; `chperm-pick-first`: its first answer
                        "chperm-search" => {
                            let q = cmd.arg.clone();
                            this.pick_override = true;
                            this.picking = false;
                            this.search.update(cx, |s, cx| s.set_value(q, window, cx));
                            this.run_search(cx);
                        }
                        "chperm-pick-first" => {
                            if let Some(id) = this.found.first().map(|f| f.0.clone()) {
                                this.picked(id, cx);
                            }
                        }
                        "chperm-pick" => {
                            this.picking = !this.picking;
                            cx.notify();
                        }
                        "chperm-add" => {
                            if let Some(user) = args.next() {
                                this.add(user.to_owned(), cx);
                            }
                        }
                        "chperm-remove" => {
                            if let Some(user) = args.next() {
                                this.remove(user.to_owned(), cx);
                            }
                        }
                        _ => {}
                    }
                }
            },
        ));
        let mut this = Self {
            state,
            channel,
            vis_busy: false,
            vis_error: None,
            people_busy: None,
            people_error: None,
            picking: false,
            pick_override: false,
            search,
            found: vec![],
            searching: false,
            search_failed: false,
            asked_search: 0,
            asked: HashSet::new(),
            gone: HashSet::new(),
            _subs: subs,
        };
        this.load_people(cx);
        this
    }

    fn server(&self, cx: &gpui::App) -> String {
        server_of(self.state.read(cx), &self.channel).unwrap_or_default()
    }

    /// The channel's own member overrides.
    fn member_overrides(&self, s: &AppState) -> std::collections::HashMap<String, Pair> {
        match s.store.channels.get(&self.channel) {
            Some(v0::Channel::TextChannel {
                member_permissions, ..
            }) => member_permissions
                .iter()
                .map(|(id, f)| (id.clone(), pair_of(f.a, f.d)))
                .collect(),
            _ => Default::default(),
        }
    }

    fn is_private(&self, s: &AppState) -> bool {
        let server = server_of(s, &self.channel).unwrap_or_default();
        visibility::is_private(s, &server, &visibility::channel_overrides(s, &self.channel))
    }

    /// Names and pictures of listed people not loaded yet: asked for once each.
    fn load_people(&mut self, cx: &mut Context<Self>) {
        let s = self.state.read(cx);
        let server = server_of(s, &self.channel).unwrap_or_default();
        let people = visibility::listed_people(&self.member_overrides(s), self.is_private(s));
        let missing: Vec<String> = people
            .into_iter()
            .filter(|id| !self.asked.contains(id) && s.store.member(&server, id).is_none())
            .collect();
        for id in missing {
            self.asked.insert(id.clone());
            let (sv, uid) = (server.clone(), id.clone());
            let known = self.state.read(cx).store.users.contains_key(&id);
            api_call(
                &self.state,
                cx,
                move |api| async move {
                    let member = api.member(&sv, &uid).await?;
                    let user = if known {
                        None
                    } else {
                        api.user(&uid).await.ok()
                    };
                    Ok((member, user))
                },
                move |this: &mut Self, r, cx| match r {
                    Ok((member, user)) => {
                        let key = (member.id.server.clone(), member.id.user.clone());
                        this.state.update(cx, |s, cx| {
                            s.store.members.insert(key, member);
                            if let Some(u) = user {
                                s.store.users.insert(u.id.clone(), u);
                            }
                            cx.notify();
                        });
                    }
                    Err(_) => {
                        this.gone.insert(id);
                        cx.notify();
                    }
                },
            );
        }
    }

    fn person(&self, s: &AppState, server: &str, id: &str) -> Person {
        // never a raw id: someone who left is named as such, and keeps Remove
        let name = if s.store.member(server, id).is_some() {
            crate::ui::people::name_in(&s.store, id, Some(server))
        } else if self.gone.contains(id) {
            t("A member who left").into_owned()
        } else {
            let n = crate::ui::people::name_in(&s.store, id, None);
            if n.is_empty() {
                t("Member").into_owned()
            } else {
                n
            }
        };
        Person {
            id: id.to_owned(),
            name,
            avatar: user_avatar(s, id, Some(server)),
        }
    }

    /// `VisibilitySection.setPrivate` / `setRole`: the default or a role's override.
    fn set_visibility(&mut self, target: String, value: Pair, cx: &mut Context<Self>) {
        if self.vis_busy {
            return;
        }
        self.vis_busy = true;
        self.vis_error = None;
        cx.notify();
        let channel = self.channel.clone();
        api_call(
            &self.state,
            cx,
            move |api| async move {
                let body = json!({ "permissions": { "allow": value.0, "deny": value.1 } });
                api.put_channel_permissions_json(&channel, &target, &body)
                    .await
            },
            |this: &mut Self, r, cx| {
                this.vis_busy = false;
                if let Err(e) = r {
                    this.vis_error = Some(e);
                }
                cx.notify();
            },
        );
    }

    /// `VisibilityPeople.save()`: one person's own override.
    fn save_member(
        &mut self,
        id: String,
        next: Pair,
        after: impl FnOnce(&mut Self, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        if self.people_busy.is_some() {
            return;
        }
        self.people_busy = Some(id.clone());
        self.people_error = None;
        cx.notify();
        let channel = self.channel.clone();
        api_call(
            &self.state,
            cx,
            move |api| async move {
                let r = api
                    .set_channel_member_permissions(
                        &channel,
                        &id,
                        zrzur_core::routes::Override {
                            allow: next.0,
                            deny: next.1,
                        },
                    )
                    .await;
                Ok(r.map(|_| ())
                    .map_err(|e| (e.kind(), crate::errors::error_text(&e))))
            },
            move |this: &mut Self, r, cx| {
                this.people_busy = None;
                match r {
                    Ok(Ok(())) => after(this, cx),
                    Ok(Err((kind, text))) => {
                        this.people_error = Some(people_message(kind.as_deref(), text))
                    }
                    Err(e) => this.people_error = Some(e),
                }
                cx.notify();
            },
        );
    }

    /// `MemberPicker`: the search field and its answers (people already
    /// listed, you and the owner left out).
    fn picker_el(
        &self,
        p: &crate::theme::Palette,
        exclude: &HashSet<&str>,
        weak: &WeakEntity<Self>,
        window: &Window,
        cx: &gpui::App,
    ) -> AnyElement {
        let text_now = self.search.read(cx).value().trim().to_owned();
        let mut picker = v_flex().gap(px(8.)).child(layout::field(
            p,
            "channel-people-search",
            Some(t("Add people").into_owned().into()),
            &self.search,
            None,
            window,
            cx,
        ));
        if !text_now.is_empty() {
            let choices: Vec<_> = self
                .found
                .iter()
                .filter(|f| !exclude.contains(f.0.as_str()))
                .collect();
            let mut results = v_flex()
                .gap(px(2.))
                .max_h(px(176.))
                .p(px(6.))
                .rounded(px(6.))
                .bg(p.field);
            if choices.is_empty() {
                let hint = if self.searching {
                    t("Searching…")
                } else if self.search_failed {
                    t("The search did not work. Try again.")
                } else {
                    t("No member with this name.")
                };
                results = results.child(layout::start(
                    text(hint.into_owned(), 13., 18., FontWeight::NORMAL, p.fg_muted)
                        .px(px(8.))
                        .py(px(4.)),
                ));
            }
            for (id, name, username, url) in choices {
                let uid = id.clone();
                let w = weak.clone();
                let hover = p.hover;
                results = results.child(
                    hrow()
                        .id(SharedString::from(format!(
                            "channel-people-picker-result-{id}"
                        )))
                        .min_h(px(36.))
                        .px(px(8.))
                        .gap(px(8.))
                        .items_center()
                        .rounded(px(6.))
                        .cursor_pointer()
                        .hover(move |d| d.bg(hover))
                        .on_click(move |_, _, cx| {
                            let _ = w.update(cx, |this, cx| this.picked(uid.clone(), cx));
                        })
                        .child(avatar(url.clone(), 24., p, None))
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .text_size(px(14.))
                                .text_color(p.fg_primary)
                                .child(name.clone()),
                        )
                        .child(div().flex_1())
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(p.fg_muted)
                                .child(format!("@{username}")),
                        ),
                );
            }
            picker = picker.child(results);
        }
        visibility::picker_box().child(picker).into_any_element()
    }

    /// (lane features) a picked person: let in / keep out (People), or a
    /// member override of their own opened in the editor (Member overrides)
    fn picked(&mut self, id: String, cx: &mut Context<Self>) {
        if self.pick_override {
            self.pick_override = false;
            self.search.update(cx, |_, cx| cx.notify());
            let (st, ch) = (self.state.clone(), self.channel.clone());
            go(&st, &ch, &format!("permissions/@{id}"), cx);
            cx.notify();
        } else {
            self.add(id, cx);
        }
    }

    /// (lane features) a member override cleared (nothing allowed, nothing denied)
    fn clear_override(&mut self, id: String, cx: &mut Context<Self>) {
        self.save_member(id, (0, 0), |_, _| {}, cx);
    }

    fn add(&mut self, id: String, cx: &mut Context<Self>) {
        let current = self.member_overrides(self.state.read(cx)).get(&id).copied();
        self.save_member(
            id,
            visibility::member_add(current),
            |this, cx| {
                this.picking = false;
                this.people_error = None;
                cx.notify();
            },
            cx,
        );
    }

    fn remove(&mut self, id: String, cx: &mut Context<Self>) {
        let current = self.member_overrides(self.state.read(cx)).get(&id).copied();
        self.save_member(id, visibility::member_remove(current), |_, _| {}, cx);
    }

    /// `MemberPicker.search`: one request after the typing rests, the last answer counts.
    fn run_search(&mut self, cx: &mut Context<Self>) {
        let text = self.search.read(cx).value().trim().to_owned();
        self.asked_search += 1;
        let mine = self.asked_search;
        if text.is_empty() {
            self.found.clear();
            self.searching = false;
            cx.notify();
            return;
        }
        self.searching = true;
        cx.notify();
        let server = self.server(cx);
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(250))
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.asked_search != mine {
                    return;
                }
                api_call(
                    &this.state,
                    cx,
                    move |api| async move { api.query_members(&server, &text).await },
                    move |this: &mut Self, r, cx| {
                        if this.asked_search != mine {
                            return;
                        }
                        this.searching = false;
                        match r {
                            Ok(q) => {
                                this.search_failed = false;
                                let s = this.state.read(cx);
                                this.found = q
                                    .users
                                    .iter()
                                    .filter(|u| u.bot.is_none())
                                    .take(8)
                                    .map(|u| {
                                        (
                                            u.id.clone(),
                                            u.display_name
                                                .clone()
                                                .unwrap_or_else(|| u.username.clone()),
                                            u.username.clone(),
                                            user_avatar(s, &u.id, None),
                                        )
                                    })
                                    .collect();
                                let users = q.users;
                                this.state.update(cx, |s, _| {
                                    for u in users {
                                        s.store.users.entry(u.id.clone()).or_insert(u);
                                    }
                                });
                            }
                            Err(_) => {
                                this.search_failed = true;
                                this.found.clear();
                            }
                        }
                        cx.notify();
                    },
                );
            });
        })
        .detach();
    }

    /// "Follow {category}?": the channel's own default and role overrides go.
    fn open_sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let title = visibility::category_of(self.state.read(cx), &self.channel)
            .map(|c| c.title.clone())
            .unwrap_or_default();
        let state = self.state.clone();
        let channel = self.channel.clone();
        layout::confirm(
            window,
            cx,
            tf("Follow {0}?", &[arg(title)]),
            t("The channel's own permissions for everyone and for roles are removed and it uses the category's. Member overrides stay.").into_owned(),
            t("Follow category").into_owned(),
            true,
            move |dialog, window, cx| {
                let channel = channel.clone();
                layout::confirm_call(&state, dialog, window, cx, move |api| async move { api.sync_channel_permissions(&channel).await }, |_| {});
            },
        );
    }

    /// The `People` rows (`VisibilityPeople`).
    #[allow(clippy::too_many_arguments)]
    fn people_rows(
        &self,
        p: &crate::theme::Palette,
        s: &AppState,
        can_edit: bool,
        is_private: bool,
        weak: &WeakEntity<Self>,
        window: &Window,
        cx: &gpui::App,
    ) -> Vec<AnyElement> {
        let server = server_of(s, &self.channel).unwrap_or_default();
        let overrides = self.member_overrides(s);
        let people = visibility::listed_people(&overrides, is_private);
        if !is_private && people.is_empty() {
            return vec![];
        }
        let me = s.store.me.clone().unwrap_or_default();
        let busy = self.people_busy.is_some();
        let mut out = vec![];

        let mut description = v_flex().child(
            if is_private {
                t("People you add here can see it, whatever their roles.")
            } else {
                t("These people can't see it, whatever their roles allow.")
            }
            .into_owned(),
        );
        if let Some(e) = &self.people_error {
            description = description.child(div().mt(px(4.)).text_color(p.error).child(e.clone()));
        }
        let mut head = row("channel-people", t("People").into_owned())
            .icon(L::Users)
            .description_el(description);
        if is_private && can_edit {
            let label = if self.picking {
                t("Close")
            } else {
                t("Add people")
            }
            .into_owned();
            let w = weak.clone();
            head = head.control(
                parts::button(p, "channel-people-add", label, Variant::Tonal)
                    .when(busy, |d| d.opacity(0.5))
                    .when(!busy, |d| {
                        d.on_click(move |_, _, cx| {
                            let _ = w.update(cx, |this, cx| {
                                this.picking = !this.picking;
                                this.pick_override = false;
                                this.people_error = None;
                                cx.notify();
                            });
                        })
                    }),
            );
        }
        out.push(head.into_any_element());

        if self.picking && is_private {
            let owner = s
                .store
                .servers
                .get(&server)
                .map(|v| v.owner.clone())
                .unwrap_or_default();
            let exclude: HashSet<&str> = people
                .iter()
                .map(|x| x.as_str())
                .chain([me.as_str(), owner.as_str()])
                .collect();
            let picker = self.picker_el(p, &exclude, weak, window, cx);
            out.push(picker);
        }

        for id in people {
            let person = self.person(s, &server, &id);
            let mut r = row(
                SharedString::from(format!("channel-person-{id}")),
                person.name.clone(),
            )
            .icon_el(avatar(person.avatar.clone(), 20., p, None))
            .description(
                if is_private {
                    t("Can see this channel")
                } else {
                    t("Can't see this channel")
                }
                .into_owned(),
            );
            if can_edit && id != me {
                let pid = person.id.clone();
                let w = weak.clone();
                r = r.control(
                    parts::button(
                        p,
                        SharedString::from(format!("channel-person-remove-{id}")),
                        t("Remove").into_owned(),
                        Variant::Text,
                    )
                    .when(busy, |d| d.opacity(0.5))
                    .when(!busy, |d| {
                        d.on_click(move |_, _, cx| {
                            let _ = w.update(cx, |this, cx| this.remove(pid.clone(), cx));
                        })
                    }),
                );
            }
            out.push(r.into_any_element());
        }
        out
    }
}

/// `VisibilityPeople.message`: the plain words for what the API refused.
fn people_message(kind: Option<&str>, fallback: String) -> String {
    match kind {
        Some("MissingPermission") => {
            t("You need “Manage permissions” to change who can see this channel.").into_owned()
        }
        Some("NotElevated") => {
            t("You can't change access for someone ranked the same as you or above you.")
                .into_owned()
        }
        Some("CannotGiveMissingPermissions") => {
            t("You can't give permissions you don't have yourself.").into_owned()
        }
        Some("NotFound") => t("This person is no longer in the server.").into_owned(),
        _ => fallback,
    }
}

impl Render for ChannelPermissionsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let weak = cx.entity().downgrade();
        let follow = cx.listener(|this, _, window, cx| this.open_sync(window, cx));
        let state = self.state.clone();
        let s = state.read(cx);
        let Some(v0::Channel::TextChannel {
            server,
            parent,
            permissions_synced,
            member_permissions,
            ..
        }) = s.store.channels.get(&self.channel).cloned()
        else {
            return div().into_any_element();
        };
        let can_edit = super::have(s, &self.channel, bits::MANAGE_PERMISSIONS);
        let mut col = page_stack();

        // ------------------------------------------------ who can see it
        if let Some(parent) = parent {
            // a thread reads every override from its channel: nothing to set here
            let parent_name = super::name_of(s, &parent);
            let title = if parent_name.is_empty() {
                t("This thread follows who can see its channel.").into_owned()
            } else {
                tf("This thread follows who can see #{0}.", &[arg(parent_name)])
            };
            col = col.child(
                parts::section(t("Who can see this channel").into_owned())
                    .row(row("channel-visibility-thread", title).icon(L::Link))
                    .render(&p),
            );
        } else {
            let overrides: Overrides = visibility::channel_overrides(s, &self.channel);
            let private = visibility::is_private(s, &server, &overrides);
            let more = self.people_rows(&p, s, can_edit, private, &weak, window, cx);
            let entity = weak.clone();
            let on_set: visibility::OnSet = Rc::new(move |target, value, _, cx| {
                let _ = entity.update(cx, |this, cx| this.set_visibility(target, value, cx));
            });
            col = col.child(visibility::section(
                &p,
                s,
                &server,
                &overrides,
                can_edit,
                self.vis_busy,
                self.vis_error.clone(),
                &Words::channel(),
                "channel",
                more,
                on_set,
            ));
        }
        // ------------------------------------------------ category
        if let Some(category) = visibility::category_of(s, &self.channel) {
            let title = category.title.clone();
            let mut sec = parts::section(t("Category").into_owned());
            if permissions_synced {
                sec = sec.row(
                    row("channel-category", tf("Follows {0}", &[arg(title)]))
                        .icon(L::Link)
                        .description(t("Permissions come from the category. Changing one here stops following it.").into_owned()),
                );
            } else {
                sec = sec.row(
                    row("channel-category", tf("Does not follow {0}", &[arg(title)]))
                        .icon(L::LockOpen)
                        .description(t("This channel uses its own permissions.").into_owned())
                        .control(
                            parts::button(
                                &p,
                                "channel-follow-category",
                                t("Follow category").into_owned(),
                                Variant::Tonal,
                            )
                            .on_click(follow),
                        ),
                );
            }
            col = col.child(sec.render(&p));
        }

        // ------------------------------------------------ default permissions
        let (st, ch) = (state.clone(), self.channel.clone());
        col = col.child(
            parts::section(t("Default permissions").into_owned())
                .row(
                    row("channel-perm-everyone", t("Everyone").into_owned())
                        .icon(L::Users)
                        .navigational()
                        .description(
                            t("Permissions available when no role overrides apply").into_owned(),
                        )
                        .on_click(move |_, cx| go(&st, &ch, "permissions/default", cx)),
                )
                .render(&p),
        );

        // ------------------------------------------------ role overrides
        let overrides = visibility::channel_overrides(s, &self.channel);
        let roles = ordered_roles(s, &server);
        let set = |id: &str| {
            overrides
                .roles
                .get(id)
                .is_some_and(|v| count_bits(v.0) > 0 || count_bits(v.1) > 0)
        };
        let role_row = |id: &str, role: &v0::Role, description: String| {
            let (st, ch, path) = (
                state.clone(),
                self.channel.clone(),
                format!("permissions/{id}"),
            );
            let on_click: Rc<dyn Fn(&mut Window, &mut gpui::App)> =
                Rc::new(move |_, cx| go(&st, &ch, &path, cx));
            element_row(
                &p,
                SharedString::from(format!("channel-perm-role-{id}")),
                Some(role_dot(&p, role.colour.as_deref())),
                role_title(s, &p, role),
                Some(description.into()),
                true,
                Some(on_click),
            )
        };
        let mut with = parts::section(t("Role overrides").into_owned());
        let mut any = false;
        for (id, role) in roles.iter().filter(|(id, _)| set(id)) {
            any = true;
            with = with.row_el(role_row(id, role, grants(overrides.roles[id])));
        }
        if !any {
            with = with.row(
                row(
                    "channel-no-overrides",
                    t("No role overrides have been configured.").into_owned(),
                )
                .icon(L::ShieldCheck),
            );
        }
        col = col.child(with.render(&p));

        // ------------------------------------------------ member overrides
        let members: Vec<(String, Pair)> = {
            let mut m: Vec<(String, Pair)> = member_permissions
                .iter()
                .map(|(id, f)| (id.clone(), pair_of(f.a, f.d)))
                .filter(|(_, v)| count_bits(v.0) > 0 || count_bits(v.1) > 0)
                .collect();
            m.sort_by(|a, b| a.0.cmp(&b.0));
            m
        };
        // (lane features) a member of one's own: "Add people" searches by
        // name and opens the editor for them; each override can be cleared
        if !members.is_empty() || can_edit {
            let mut sec = parts::section(t("Member overrides").into_owned());
            if can_edit {
                let w = weak.clone();
                let label = if self.pick_override {
                    t("Close")
                } else {
                    t("Add people")
                }
                .into_owned();
                sec = sec.row(
                    row("channel-override-add", t("Members").into_owned())
                        .icon(L::UserPlus)
                        .control(
                            parts::button(&p, "channel-override-add-btn", label, Variant::Tonal)
                                .on_click(move |_, _, cx| {
                                    let _ = w.update(cx, |this, cx| {
                                        this.pick_override = !this.pick_override;
                                        this.picking = false;
                                        cx.notify();
                                    });
                                }),
                        ),
                );
                if self.pick_override {
                    let me = s.store.me.clone().unwrap_or_default();
                    let owner = s
                        .store
                        .servers
                        .get(&server)
                        .map(|v| v.owner.clone())
                        .unwrap_or_default();
                    let exclude: HashSet<&str> = members
                        .iter()
                        .map(|m| m.0.as_str())
                        .chain([me.as_str(), owner.as_str()])
                        .collect();
                    sec = sec.child(self.picker_el(&p, &exclude, &weak, window, cx));
                }
            }
            let busy = self.people_busy.is_some();
            for (id, value) in members {
                let person = self.person(s, &server, &id);
                let (st, ch, path) = (
                    state.clone(),
                    self.channel.clone(),
                    format!("permissions/@{id}"),
                );
                sec = sec.row(
                    row(
                        SharedString::from(format!("channel-perm-member-{id}")),
                        person.name,
                    )
                    .icon_el(avatar(person.avatar, 20., &p, None))
                    .navigational()
                    .description(grants(value))
                    .on_click(move |_, cx| go(&st, &ch, &path, cx))
                    .when(can_edit, |r| {
                        let (w, uid) = (weak.clone(), id.clone());
                        r.control(
                            parts::button(
                                &p,
                                SharedString::from(format!("channel-override-remove-{id}")),
                                t("Remove").into_owned(),
                                Variant::Text,
                            )
                            .when(busy, |d| d.opacity(0.5))
                            .when(!busy, |d| {
                                d.on_click(move |_, _, cx| {
                                    cx.stop_propagation();
                                    let _ = w.update(cx, |this, cx| {
                                        this.clear_override(uid.clone(), cx)
                                    });
                                })
                            }),
                        )
                    }),
                );
            }
            col = col.child(sec.render(&p));
        }

        // ------------------------------------------------ roles without overrides
        let mut without = parts::section(t("Roles with No Overrides").into_owned());
        let mut any = false;
        for (id, role) in roles.iter().filter(|(id, _)| !set(id)) {
            any = true;
            without = without.row_el(role_row(id, role, t("No permissions set yet").into_owned()));
        }
        if !any {
            without = without.row(
                row(
                    "channel-all-overrides",
                    t("All roles have overrides.").into_owned(),
                )
                .icon(L::ShieldCheck),
            );
        }
        col.child(without.render(&p)).into_any_element()
    }
}

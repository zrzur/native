//! A category's settings, ported from the web's `CategorySettings.tsx`,
//! `category/Overview.tsx` (name, note, channels inside and following the
//! category), `category/CategoryPermissionsOverview.tsx` (who can see it,
//! @everyone and role overrides) and `category/category.ts`.

use std::rc::Rc;

use gpui::{
    AnyView, AppContext, Context, Entity, IntoElement, ParentElement, Render, SharedString,
    StatefulInteractiveElement, Styled, Window, div, px,
};
use gpui_component::input::InputState;
use gpui_kit_assets::IconName as L;
use serde_json::json;
use zrzur_core::models as v0;
use zrzur_i18n::t;

use super::super::layout::{self, bits, element_row, error_text, field, form_panel, page_stack};
use super::super::permissions::Target;
use super::perms::{PermPage, grants};
use super::visibility::{self, Overrides, Pair, Words, pair_of, sees};
use super::{Empty, count_bits, form_buttons, go, ordered_roles, role_dot, role_title};
use crate::state::AppState;
use crate::ui::settings::parts::{self, Variant, row};
use crate::ui::settings::{Entry, Group};
use crate::ui::{api_call, arg, colors, tf};

/// The server's permission bits for you (`server.havePermission`).
fn have_server(s: &AppState, server: &str, bit: u64) -> bool {
    zrzur_core::permissions::Perms::new(&s.store).server(server) & bit == bit
}

fn category<'a>(s: &'a AppState, server: &str, id: &str) -> Option<&'a v0::Category> {
    s.store
        .servers
        .get(server)?
        .categories
        .as_ref()?
        .iter()
        .find(|c| c.id == id)
}

/// `channelsOf`: the channels of the category this account knows.
fn channels_of(s: &AppState, c: &v0::Category) -> Vec<String> {
    c.channels
        .iter()
        .filter(|id| s.store.channels.contains_key(*id))
        .cloned()
        .collect()
}

/// `CategorySettings.list()`.
pub fn groups_for(s: &AppState, server: &str) -> Vec<Group> {
    let entry = |id: &'static str, icon: L, label: String, description: Option<String>| Entry {
        id,
        pages: &[],
        icon,
        label,
        description,
        danger: false,
    };
    let mut out = vec![Group {
        title: t("General").into_owned(),
        entries: vec![entry(
            "overview",
            L::Info,
            t("Overview").into_owned(),
            Some(t("The name, the note and the channels inside.").into_owned()),
        )],
    }];
    if have_server(s, server, bits::MANAGE_PERMISSIONS) {
        out.push(Group {
            title: t("Access").into_owned(),
            entries: vec![entry(
                "permissions",
                L::ShieldCheck,
                t("Permissions").into_owned(),
                Some(t("Who can see this category and what they can do in it.").into_owned()),
            )],
        });
    }
    if have_server(s, server, bits::MANAGE_CHANNEL) {
        let mut e = entry("delete", L::Trash, t("Delete category").into_owned(), None);
        e.danger = true;
        out.push(Group {
            title: String::new(),
            entries: vec![e],
        });
    }
    out
}

/// "Delete category": the `delete_category` modal; `on_deleted` closes the settings.
pub fn delete(
    window: &mut Window,
    cx: &mut gpui::App,
    state: &Entity<AppState>,
    server: &str,
    category: &str,
    on_deleted: Option<Box<dyn Fn(&mut Window, &mut gpui::App)>>,
) {
    crate::ui::modals::manage::open_delete_category(
        window, cx, state, server, category, on_deleted,
    );
}

/// `CategorySettings.render()`.
pub fn page(
    state: Entity<AppState>,
    server: String,
    category_id: String,
    page: String,
    window: &mut Window,
    cx: &mut gpui::App,
) -> AnyView {
    let exists = category(state.read(cx), &server, &category_id).is_some();
    if !exists {
        return cx.new(|_| Gone).into();
    }
    if let Some(rest) = page.strip_prefix("permissions/") {
        let target = if rest == "default" {
            Target::CategoryDefault {
                server,
                category: category_id.clone(),
            }
        } else {
            Target::CategoryRole {
                server,
                category: category_id.clone(),
                role: rest.to_owned(),
            }
        };
        return cx
            .new(|cx| PermPage::new(state, category_id, target, window, cx))
            .into();
    }
    match page.as_str() {
        "permissions" => cx
            .new(|cx| CategoryPermissionsPage::new(state, server, category_id, cx))
            .into(),
        "overview" | "" => cx
            .new(|cx| CategoryOverviewPage::new(state, server, category_id, window, cx))
            .into(),
        _ => cx.new(|_| Empty).into(),
    }
}

/// "This category is no longer here."
struct Gone;

impl Render for Gone {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        super::gone(
            &p,
            t("This category is no longer here.").into_owned(),
            t("It was deleted, or you can no longer see it.").into_owned(),
        )
    }
}

// ------------------------------------------------------------- overview

pub struct CategoryOverviewPage {
    state: Entity<AppState>,
    server: String,
    category: String,
    title: Entity<InputState>,
    note: Entity<InputState>,
    stored: (String, String),
    saving: bool,
    error: Option<String>,
}

impl CategoryOverviewPage {
    fn new(
        state: Entity<AppState>,
        server: String,
        category_id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let stored = Self::stored_of(state.read(cx), &server, &category_id);
        let title = cx.new(|cx| InputState::new(window, cx).default_value(stored.0.clone()));
        let note = cx.new(|cx| {
            InputState::new(window, cx)
                .default_value(stored.1.clone())
                .placeholder(t("One short line about this category").into_owned())
        });
        cx.observe(&title, |_, _, cx| cx.notify()).detach();
        cx.observe(&note, |_, _, cx| cx.notify()).detach();
        cx.observe_in(&state, window, |this: &mut Self, _, window, cx| {
            let now = Self::stored_of(this.state.read(cx), &this.server, &this.category);
            if now != this.stored {
                if this.title.read(cx).value() == this.stored.0.as_str() {
                    let v = now.0.clone();
                    this.title.update(cx, |i, cx| i.set_value(v, window, cx));
                }
                if this.note.read(cx).value() == this.stored.1.as_str() {
                    let v = now.1.clone();
                    this.note.update(cx, |i, cx| i.set_value(v, window, cx));
                }
                this.stored = now;
            }
            cx.notify();
        })
        .detach();
        // debug: `cat-title <text>`, `cat-save`, `cat-follow <channel|all>`
        cx.subscribe_in(
            &state,
            window,
            |this: &mut Self, _, ev: &crate::state::StateEvent, window, cx| {
                if let crate::state::StateEvent::Dev(cmd) = ev {
                    match cmd.name.as_str() {
                        "cat-title" => {
                            let v = cmd.arg.clone();
                            this.title.update(cx, |i, cx| i.set_value(v, window, cx));
                        }
                        "cat-save" => this.save(cx),
                        "cat-follow" => {
                            let own = this.own(this.state.read(cx));
                            let list = if cmd.arg == "all" {
                                own
                            } else {
                                own.into_iter().filter(|c| *c == cmd.arg).collect()
                            };
                            this.open_follow(list, window, cx);
                        }
                        _ => {}
                    }
                }
            },
        )
        .detach();
        Self {
            state,
            server,
            category: category_id,
            title,
            note,
            stored,
            saving: false,
            error: None,
        }
    }

    fn stored_of(s: &AppState, server: &str, id: &str) -> (String, String) {
        category(s, server, id)
            .map(|c| (c.title.clone(), c.description.clone().unwrap_or_default()))
            .unwrap_or_default()
    }

    fn texts(&self, cx: &gpui::App) -> (String, String) {
        (
            self.title.read(cx).value().to_string(),
            self.note.read(cx).value().to_string(),
        )
    }

    /// Channels with their own permissions that you can make follow.
    fn own(&self, s: &AppState) -> Vec<String> {
        let Some(c) = category(s, &self.server, &self.category) else {
            return vec![];
        };
        channels_of(s, c)
            .into_iter()
            .filter(|id| {
                matches!(
                    s.store.channels.get(id),
                    Some(v0::Channel::TextChannel {
                        permissions_synced: false,
                        ..
                    })
                ) && super::have(s, id, bits::MANAGE_PERMISSIONS)
            })
            .collect()
    }

    fn reset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (a, b) = self.stored.clone();
        self.title.update(cx, |i, cx| i.set_value(a, window, cx));
        self.note.update(cx, |i, cx| i.set_value(b, window, cx));
        self.error = None;
        cx.notify();
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let (title, note) = self.texts(cx);
        if self.saving
            || (title.clone(), note.clone()) == self.stored
            || !(1..=32).contains(&title.trim().chars().count())
            || note.chars().count() > 120
        {
            return;
        }
        let mut body = json!({});
        if title != self.stored.0 {
            body["title"] = title.trim().into();
        }
        if note != self.stored.1 {
            body["description"] = note.trim().into();
        }
        let path = format!(
            "/servers/{}/categories/{}",
            zrzur_core::api::seg(&self.server),
            zrzur_core::api::seg(&self.category)
        );
        self.saving = true;
        self.error = None;
        cx.notify();
        api_call(
            &self.state,
            cx,
            move |api| async move { api.patch::<serde_json::Value>(&path, &body).await },
            |this: &mut Self, r, cx| {
                this.saving = false;
                if let Err(e) = r {
                    this.error = Some(e);
                }
                cx.notify();
            },
        );
    }

    /// "Follow the category?" for one channel, or all with their own permissions.
    fn open_follow(&mut self, channels: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        if channels.is_empty() {
            return;
        }
        let s = self.state.read(cx);
        let names = channels
            .iter()
            .map(|c| super::name_of(s, c))
            .collect::<Vec<_>>()
            .join(", ");
        let state = self.state.clone();
        layout::confirm(
            window,
            cx,
            t("Follow the category?").into_owned(),
            format!(
                "{}\n\n{names}",
                t(
                    "The channel's own permissions for everyone and for roles are removed and it uses the category's. Member overrides stay."
                )
            ),
            t("Follow category").into_owned(),
            true,
            move |dialog, window, cx| {
                let list = channels.clone();
                layout::confirm_call(
                    &state,
                    dialog,
                    window,
                    cx,
                    move |api| async move {
                        for c in list {
                            api.sync_channel_permissions(&c).await?;
                        }
                        Ok(())
                    },
                    |_| {},
                );
            },
        );
    }
}

impl Render for CategoryOverviewPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let weak = cx.entity().downgrade();
        let (title, note) = self.texts(cx);
        let dirty = (title.clone(), note.clone()) != self.stored;
        let valid = (1..=32).contains(&title.trim().chars().count()) && note.chars().count() <= 120;

        let info = parts::section(t("Category info").into_owned())
            .child(
                form_panel()
                    .child(field(
                        &p,
                        "category-title",
                        Some(t("Category name").into_owned().into()),
                        &self.title,
                        Some(32),
                        window,
                        cx,
                    ))
                    .child(field(
                        &p,
                        "category-description",
                        Some(t("Note (optional)").into_owned().into()),
                        &self.note,
                        Some(120),
                        window,
                        cx,
                    )),
            )
            .render(&p);
        let (w1, w2) = (weak.clone(), weak.clone());
        let buttons = form_buttons(
            &p,
            "category-overview",
            t("Save").into_owned(),
            dirty,
            valid,
            self.saving,
            move |window, cx| {
                let _ = w1.update(cx, |this, cx| this.reset(window, cx));
            },
            move |_, cx| {
                let _ = w2.update(cx, |this, cx| this.save(cx));
            },
        );

        let s = self.state.read(cx);
        let Some(c) = category(s, &self.server, &self.category) else {
            return div().into_any_element();
        };
        let channels = channels_of(s, c);
        let hidden = c.channels.len() - channels.len();
        let own = self.own(s);
        let mut sec = parts::section(t("Channels in this category").into_owned())
            .description(t("A channel follows the category's permissions until you change permissions on the channel itself.").into_owned());
        if own.len() > 1 {
            let w = weak.clone();
            let list = own.clone();
            sec = sec.aside(
                parts::button(
                    &p,
                    "category-follow-all",
                    t("Make all follow").into_owned(),
                    Variant::Text,
                )
                .on_click(move |_, window, cx| {
                    let list = list.clone();
                    let _ = w.update(cx, |this, cx| this.open_follow(list, window, cx));
                }),
            );
        }
        if channels.is_empty() {
            sec = sec.row(
                row(
                    "category-no-channels",
                    t("No channels in this category yet.").into_owned(),
                )
                .icon(L::Hash),
            );
        }
        for id in &channels {
            let i = super::info(s, id);
            let synced = matches!(
                s.store.channels.get(id),
                Some(v0::Channel::TextChannel {
                    permissions_synced: true,
                    ..
                })
            );
            let name = super::name_of(s, id);
            let mut r = row(
                SharedString::from(format!("category-channel-{id}")),
                name.clone(),
            )
            .icon(if i.voice { L::Volume2 } else { L::Hash })
            .description(
                if synced {
                    t("Follows the category")
                } else {
                    t("Own permissions")
                }
                .into_owned(),
            );
            if own.contains(id) {
                let (w, cid) = (weak.clone(), id.clone());
                r = r.control(
                    parts::button(
                        &p,
                        SharedString::from(format!("category-follow-{id}")),
                        t("Follow category").into_owned(),
                        Variant::Tonal,
                    )
                    .on_click(move |_, window, cx| {
                        let _ = w.update(cx, |this, cx| {
                            this.open_follow(vec![cid.clone()], window, cx)
                        });
                    }),
                );
            }
            sec = sec.row(r);
        }
        if hidden > 0 {
            sec = sec.row(
                row(
                    "category-hidden",
                    tf(
                        "Channels here that are hidden from you: {0}",
                        &[(hidden as i64).into()],
                    ),
                )
                .icon(L::Lock),
            );
        }
        let mut form = gpui_component::v_flex()
            .w_full()
            .gap(px(24.))
            .child(info)
            .child(buttons);
        if let Some(e) = &self.error {
            form = form.child(error_text(&p, e.clone()));
        }
        page_stack()
            .child(form)
            .child(sec.render(&p))
            .into_any_element()
    }
}

// ------------------------------------------------------------- permissions

pub struct CategoryPermissionsPage {
    state: Entity<AppState>,
    server: String,
    category: String,
    busy: bool,
    error: Option<String>,
}

/// `seenByRoleOutside`: kept out of the category, let into the channel.
fn seen_by_role_outside(
    base: u64,
    category: &Overrides,
    channel: &Overrides,
    role: &str,
    permissions: Pair,
) -> bool {
    let inside = sees(
        base,
        category.everyone,
        Some((permissions, category.roles.get(role).copied())),
    );
    let here = sees(
        base,
        channel.everyone,
        Some((permissions, channel.roles.get(role).copied())),
    );
    !inside && here
}

impl CategoryPermissionsPage {
    fn new(
        state: Entity<AppState>,
        server: String,
        category_id: String,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        Self {
            state,
            server,
            category: category_id,
            busy: false,
            error: None,
        }
    }

    /// `server.setCategoryPermissions(category, target, value)`.
    fn set(&mut self, target: String, value: Pair, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.error = None;
        cx.notify();
        let path = format!(
            "/servers/{}/categories/{}/permissions/{}",
            zrzur_core::api::seg(&self.server),
            zrzur_core::api::seg(&self.category),
            zrzur_core::api::seg(&target)
        );
        api_call(
            &self.state,
            cx,
            move |api| async move {
                api.put::<serde_json::Value>(
                    &path,
                    &json!({ "permissions": { "allow": value.0, "deny": value.1 } }),
                )
                .await
            },
            |this: &mut Self, r, cx| {
                this.busy = false;
                if let Err(e) = r {
                    this.error = Some(e);
                }
                cx.notify();
            },
        );
    }
}

impl Render for CategoryPermissionsPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let weak = cx.entity().downgrade();
        let state = self.state.clone();
        let s = state.read(cx);
        let Some(c) = category(s, &self.server, &self.category) else {
            return div().into_any_element();
        };
        let overrides = visibility::category_overrides(c);
        let base = visibility::server_default(s, &self.server);
        let roles = ordered_roles(s, &self.server);
        let can_edit = have_server(s, &self.server, bits::MANAGE_PERMISSIONS);

        let on_set: visibility::OnSet = Rc::new(move |target, value, _, cx| {
            let _ = weak.update(cx, |this, cx| this.set(target, value, cx));
        });
        let mut col = page_stack().child(visibility::section(
            &p,
            s,
            &self.server,
            &overrides,
            can_edit,
            self.busy,
            self.error.clone(),
            &Words::category(),
            "category",
            vec![],
            on_set,
        ));

        // channels a private category does not hide
        if visibility::is_private(s, &self.server, &overrides) {
            let open: Vec<String> = channels_of(s, c)
                .into_iter()
                .filter(|id| {
                    let Some(v0::Channel::TextChannel {
                        permissions_synced: false,
                        default_permissions,
                        role_permissions,
                        ..
                    }) = s.store.channels.get(id)
                    else {
                        return false;
                    };
                    let own = Overrides {
                        everyone: default_permissions
                            .as_ref()
                            .map(|f| pair_of(f.a, f.d))
                            .unwrap_or((0, 0)),
                        roles: role_permissions
                            .iter()
                            .map(|(r, f)| (r.clone(), pair_of(f.a, f.d)))
                            .collect(),
                    };
                    sees(base, own.everyone, None)
                        || roles.iter().any(|(rid, role)| {
                            seen_by_role_outside(
                                base,
                                &overrides,
                                &own,
                                rid,
                                pair_of(role.permissions.a, role.permissions.d),
                            )
                        })
                })
                .map(|id| super::name_of(s, &id))
                .collect();
            if !open.is_empty() {
                let (st, cat) = (state.clone(), self.category.clone());
                col = col.child(
                    parts::untitled()
                        .row(
                            row("category-still-open", t("Some channels here can be seen by people outside this category").into_owned())
                                .icon(L::TriangleAlert)
                                .description(tf("They have their own permissions: {0}. Make them follow the category in Overview.", &[arg(open.join(", "))]))
                                .navigational()
                                .on_click(move |_, cx| go(&st, &cat, "overview", cx)),
                        )
                        .render(&p),
                );
            }
        }

        let (st, cat) = (state.clone(), self.category.clone());
        col = col.child(
            parts::section(t("Default permissions").into_owned())
                .description(
                    t("Channels that follow this category use these permissions.").into_owned(),
                )
                .row(
                    row("category-perm-everyone", t("Everyone").into_owned())
                        .icon(L::Users)
                        .navigational()
                        .description(
                            t("Permissions available when no role overrides apply").into_owned(),
                        )
                        .on_click(move |_, cx| go(&st, &cat, "permissions/default", cx)),
                )
                .render(&p),
        );

        let set = |id: &str| {
            overrides
                .roles
                .get(id)
                .is_some_and(|v| count_bits(v.0) > 0 || count_bits(v.1) > 0)
        };
        let role_row = |id: &str, role: &v0::Role, description: String| {
            let (st, cat, path) = (
                state.clone(),
                self.category.clone(),
                format!("permissions/{id}"),
            );
            let on_click: Rc<dyn Fn(&mut Window, &mut gpui::App)> =
                Rc::new(move |_, cx| go(&st, &cat, &path, cx));
            element_row(
                &p,
                SharedString::from(format!("category-perm-role-{id}")),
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
            with = with.child(role_row(id, role, grants(overrides.roles[id])));
        }
        if !any {
            with = with.row(
                row(
                    "category-no-overrides",
                    t("No role overrides have been configured.").into_owned(),
                )
                .icon(L::ShieldCheck),
            );
        }
        col = col.child(with.render(&p));

        let without: Vec<_> = roles.iter().filter(|(id, _)| !set(id)).collect();
        if !without.is_empty() {
            let mut sec = parts::section(t("Roles with No Overrides").into_owned());
            for (id, role) in without {
                sec = sec.child(role_row(id, role, t("No permissions set yet").into_owned()));
            }
            col = col.child(sec.render(&p));
        }
        col.into_any_element()
    }
}

//! The role editor, ported from the web's `roles/ServerRoleEditor.tsx`
//! (name, colour with its light and dark preview, icon, "Show members
//! separately", the permissions, Manage: view as role, role ID, delete),
//! `ui/components/design/ColourPicker.tsx`, `modal/modals/DeleteRole.tsx`
//! and `roles/ViewAsRoleRow.tsx` (`ViewAsRoleRow`, `EveryoneRoleEditor`).

#[allow(unused_imports)]
use crate::ui::kit::select::{SelectItem, SelectMenu}; // (lane controls) the app's one select
use gpui::{
    App, AppContext, ClipboardItem, Context, Entity, FontWeight, Hsla, InteractiveElement,
    IntoElement, ParentElement, PathPromptOptions, Render, SharedString,
    StatefulInteractiveElement, Styled, Window, div, img, prelude::FluentBuilder, px,
};
use gpui_component::{Icon, input::InputState, v_flex};
use gpui_kit_assets::IconName as L;
use serde_json::{Value, json};
use zrzur_core::models as v0;
use zrzur_i18n::t;
use zrzur_logic::text::role_name_style::NameParts;

use super::layout::{self, field, form_panel, media_row, my_ranking, navigate, page_stack};
use super::permissions::{self, PermEditor, Target};
use crate::state::{AppState, Route};
use crate::ui::settings::parts::{self, Variant, hrow, row};
use crate::ui::settings::profile_look::ProfileLook;
use crate::ui::{api_call, colors};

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

/// The icon field: the stored picture (or none), or a file picked from disk.
#[derive(Clone, PartialEq)]
enum IconValue {
    Stored(Option<String>),
    Picked(std::path::PathBuf),
}

pub struct ServerRoleEditor {
    state: Entity<AppState>,
    server: String,
    role: String,
    name: Entity<InputState>,
    stored_name: String,
    colour: Option<String>,
    stored_colour: Option<String>,
    hoist: bool,
    stored_hoist: bool,
    icon: IconValue,
    stored_icon: IconValue,
    form_pending: bool,
    perms: PermEditor,
    /// `LinkedRoleRow`: the service members link to take this role ("" off;
    /// `None` while loading).
    linked: Option<String>,
    linked_error: Option<String>,
    /// the role's name style (proposal 0052), in the profile's name style
    /// form; `stored_style` is it as saved (`{}` for none)
    look: Entity<ProfileLook>,
    stored_style: Value,
}

/// A role's name style as saved: only the name fields, `{}` for none
fn stored_style_of(server: &str, role: &str) -> Value {
    NameParts::from_json(
        &zrzur_core::role_name_style::role_style(server, role).unwrap_or_else(|| json!({})),
    )
    .to_json()
}

/// `LINKED_ROLE_SERVICES` with their proper names (the same in every language).
const LINKED_SERVICES: [(&str, &str); 8] = [
    ("steam", "Steam"),
    ("twitch", "Twitch"),
    ("github", "GitHub"),
    ("battlenet", "Battle.net"),
    ("spotify", "Spotify"),
    ("xbox", "Xbox"),
    ("playstation", "PlayStation"),
    ("bluesky", "Bluesky"),
];

fn icon_of(s: &AppState, role: Option<&v0::Role>) -> Option<String> {
    role.and_then(|r| r.icon.as_ref())
        .and_then(|f| crate::ui::avatar::file_url(s, f))
}

/// The content type of a picked picture, by its name.
pub fn mime_of(name: &str) -> &'static str {
    let lower = name.to_lowercase();
    if lower.ends_with(".png") {
        "image/png"
    } else if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
        "image/jpeg"
    } else if lower.ends_with(".gif") {
        "image/gif"
    } else if lower.ends_with(".webp") {
        "image/webp"
    } else {
        "application/octet-stream"
    }
}

impl ServerRoleEditor {
    pub fn new(
        state: Entity<AppState>,
        server: String,
        role: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let s = state.read(cx);
        let r = s
            .store
            .servers
            .get(&server)
            .and_then(|v| v.roles.get(&role))
            .cloned();
        let stored_name = r.as_ref().map(|r| r.name.clone()).unwrap_or_default();
        let stored_colour = r.as_ref().and_then(|r| r.colour.clone());
        let stored_hoist = r.as_ref().is_some_and(|r| r.hoist);
        let stored_icon = IconValue::Stored(icon_of(s, r.as_ref()));
        let perms = PermEditor::new(
            Target::ServerRole {
                server: server.clone(),
                role: role.clone(),
            },
            s,
        );
        let name = cx.new(|cx| InputState::new(window, cx).default_value(stored_name.clone()));
        cx.observe(&name, |_, _, cx| cx.notify()).detach();
        let stored_style = stored_style_of(&server, &role);
        let look = cx.new(|_| ProfileLook::for_role(state.clone(), stored_style.clone()));
        cx.observe(&look, |_, _, cx| cx.notify()).detach();
        cx.observe(&state, |this: &mut Self, _, cx| {
            this.follow(cx);
            cx.notify();
        })
        .detach();
        // debug: `role-colour <#hex|none>`, `role-hoist`, `role-save`, `role-delete`
        cx.subscribe_in(
            &state,
            window,
            |this, _, ev: &crate::state::StateEvent, window, cx| {
                if let crate::state::StateEvent::Dev(cmd) = ev {
                    match cmd.name.as_str() {
                        "role-colour" => {
                            this.colour = (cmd.arg != "none").then(|| cmd.arg.clone());
                            cx.notify();
                        }
                        "role-hoist" => {
                            this.hoist = !this.hoist;
                            cx.notify();
                        }
                        // `role-name-style <json>`: the form shows that style (not saved)
                        "role-name-style" => {
                            let style = serde_json::from_str::<Value>(&cmd.arg)
                                .map(|v| NameParts::from_json(&v).to_json())
                                .unwrap_or_else(|_| json!({}));
                            let saved = this.stored_style.clone();
                            this.look.update(cx, |l, cx| {
                                l.replace(style, false, cx);
                                l.replace(saved, true, cx);
                            });
                        }
                        "role-save" => this.save(window, cx),
                        "role-delete" => this.delete(window, cx),
                        "role-linked" => this.set_linked(
                            if cmd.arg == "off" {
                                String::new()
                            } else {
                                cmd.arg.clone()
                            },
                            cx,
                        ),
                        // test clean-up: delete without the dialog
                        "role-delete-now" => {
                            let (server, role) = (this.server.clone(), this.role.clone());
                            api_call(
                                &this.state,
                                cx,
                                move |api| async move { api.delete_role(&server, &role).await },
                                |this: &mut Self, r, cx| match r {
                                    Ok(()) => navigate(
                                        &this.state.clone(),
                                        &this.server.clone(),
                                        "roles",
                                        cx,
                                    ),
                                    Err(e) => {
                                        this.perms.error = Some(e);
                                        cx.notify();
                                    }
                                },
                            );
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
            role,
            name,
            stored_name,
            colour: stored_colour.clone(),
            stored_colour,
            hoist: stored_hoist,
            stored_hoist,
            icon: stored_icon.clone(),
            stored_icon,
            form_pending: false,
            perms,
            linked: None,
            linked_error: None,
            look,
            stored_style,
        }
        .load_linked(cx)
    }

    /// `linkedRolesApi.list`: which service (if any) gives this role.
    fn load_linked(self, cx: &mut Context<Self>) -> Self {
        let (server, role) = (self.server.clone(), self.role.clone());
        api_call(
            &self.state,
            cx,
            move |api| async move { api.server_linked_roles(&server).await },
            move |this: &mut Self, r, cx| {
                match r {
                    Ok(list) => {
                        let found = list
                            .as_array()
                            .into_iter()
                            .flatten()
                            .find(|l| l.get("role").and_then(|v| v.as_str()) == Some(role.as_str()))
                            .and_then(|l| l.get("service").and_then(|v| v.as_str()))
                            .unwrap_or_default();
                        this.linked = Some(found.to_owned());
                    }
                    Err(e) => this.linked_error = Some(e),
                }
                cx.notify();
            },
        );
        self
    }

    /// `LinkedRoleRow` `change(service)`: PUT the service, or DELETE for Off.
    fn set_linked(&mut self, service: String, cx: &mut Context<Self>) {
        if self.linked.as_deref() == Some(service.as_str()) {
            return;
        }
        self.linked_error = None;
        let before = self.linked.replace(service.clone());
        cx.notify();
        let (server, role) = (self.server.clone(), self.role.clone());
        api_call(
            &self.state,
            cx,
            move |api| async move { api.set_linked_role(&server, &role, &service).await },
            move |this: &mut Self, r, cx| {
                if let Err(e) = r {
                    this.linked = before.clone();
                    this.linked_error = Some(e);
                }
                cx.notify();
            },
        );
    }

    /// The fields follow the server while they are not edited.
    fn follow(&mut self, cx: &mut Context<Self>) {
        let s = self.state.read(cx);
        self.perms.sync(s);
        let Some(r) = s
            .store
            .servers
            .get(&self.server)
            .and_then(|v| v.roles.get(&self.role))
            .cloned()
        else {
            return;
        };
        if self.colour == self.stored_colour {
            self.colour = r.colour.clone();
        }
        self.stored_colour = r.colour.clone();
        if self.hoist == self.stored_hoist {
            self.hoist = r.hoist;
        }
        self.stored_hoist = r.hoist;
        let icon = IconValue::Stored(icon_of(s, Some(&r)));
        if self.icon == self.stored_icon {
            self.icon = icon.clone();
        }
        self.stored_icon = icon;
        self.stored_name = r.name;
        // the name style follows too while it is not edited
        let style = stored_style_of(&self.server, &self.role);
        if style != self.stored_style {
            let edited = self.style_value(cx) != self.stored_style;
            self.stored_style = style.clone();
            self.look.update(cx, |l, cx| l.replace(style, edited, cx));
        }
    }

    /// The name style as edited now: only the name fields, `{}` for none
    fn style_value(&self, cx: &App) -> Value {
        NameParts::from_json(self.look.read(cx).style()).to_json()
    }

    fn name_value(&self, cx: &App) -> String {
        self.name.read(cx).value().to_string()
    }

    fn form_dirty(&self, cx: &App) -> bool {
        self.name_value(cx) != self.stored_name
            || self.colour != self.stored_colour
            || self.hoist != self.stored_hoist
            || self.icon != self.stored_icon
            || self.style_value(cx) != self.stored_style
    }

    fn form_can_save(&self, cx: &App) -> bool {
        let n = self.name_value(cx).trim().chars().count();
        (1..=32).contains(&n)
    }

    fn reset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.stored_name.clone();
        self.name.update(cx, |i, cx| i.set_value(name, window, cx));
        self.colour = self.stored_colour.clone();
        self.hoist = self.stored_hoist;
        self.icon = self.stored_icon.clone();
        let style = self.stored_style.clone();
        self.look.update(cx, |l, cx| l.replace(style, false, cx));
        self.perms.reset();
        cx.notify();
    }

    /// `save()`: the role's form first, then the permissions.
    fn save(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if self.form_pending || self.perms.pending {
            return;
        }
        if !self.form_dirty(cx) {
            permissions::save(&self.state.clone(), |v: &mut Self| &mut v.perms, self, cx);
            return;
        }
        if !self.form_can_save(cx) {
            return;
        }
        let mut remove: Vec<&str> = vec![];
        let mut body = json!({});
        let name = self.name_value(cx).trim().to_owned();
        if name != self.stored_name {
            body["name"] = name.into();
        }
        if self.hoist != self.stored_hoist {
            body["hoist"] = self.hoist.into();
        }
        if self.colour != self.stored_colour {
            match &self.colour {
                Some(c) => body["colour"] = c.clone().into(),
                None => remove.push("Colour"),
            }
        }
        // a name style: `{}` takes it off (the server reads an empty one as
        // `remove: ["NameStyle"]`, which the pinned models do not know yet)
        let style = self.style_value(cx);
        if style != self.stored_style {
            body["name_style"] = style.clone();
        }
        let picked = match &self.icon {
            IconValue::Picked(path) if self.icon != self.stored_icon => Some(path.clone()),
            IconValue::Stored(None) if self.icon != self.stored_icon => {
                remove.push("Icon");
                None
            }
            _ => None,
        };
        body["remove"] = json!(remove);
        let base = self
            .state
            .read(cx)
            .config
            .as_ref()
            .and_then(|c| c.files_url())
            .unwrap_or_default();
        let (server, role) = (self.server.clone(), self.role.clone());
        self.form_pending = true;
        self.perms.error = None;
        cx.notify();
        api_call(
            &self.state,
            cx,
            move |api| async move {
                let mut body = body;
                if let Some(path) = picked {
                    let bytes = std::fs::read(&path)
                        .map_err(|e| zrzur_core::ApiError::Decode(e.to_string()))?;
                    let filename = path
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| "icon.png".into());
                    let id = api
                        .upload(&base, "icons", &filename, &bytes, mime_of(&filename))
                        .await?;
                    body["icon"] = id.into();
                }
                // sent as it is: `name_style` is not in the pinned models
                api.patch::<v0::Role>(&format!("/servers/{server}/roles/{role}"), &body)
                    .await
            },
            move |this: &mut Self, r, cx| {
                this.form_pending = false;
                match r {
                    Ok(role) => {
                        // the name style as the server took it (its event follows)
                        let empty = style.as_object().is_none_or(|o| o.is_empty());
                        zrzur_core::role_name_style::set_role_style(
                            &this.server,
                            &this.role,
                            (!empty).then(|| style.clone()),
                        );
                        this.stored_style = style.clone();
                        let saved = style.clone();
                        this.look.update(cx, |l, cx| l.replace(saved, false, cx));
                        this.stored_name = role.name.clone();
                        this.stored_colour = role.colour.clone();
                        this.stored_hoist = role.hoist;
                        let icon = IconValue::Stored(icon_of(this.state.read(cx), Some(&role)));
                        this.icon = icon.clone();
                        this.stored_icon = icon;
                        // then the permissions, if they changed
                        let state = this.state.clone();
                        permissions::save(&state, |v: &mut Self| &mut v.perms, this, cx);
                    }
                    Err(e) => this.perms.error = Some(e),
                }
                cx.notify();
            },
        );
    }

    fn pick_icon(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(t("Change role icon").into_owned().into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(path) = paths.into_iter().next()
            {
                let _ = this.update(cx, |this, cx| {
                    this.icon = IconValue::Picked(path);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// The `delete_role` modal (modals/manage.rs); back to the roles after.
    fn delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (state, server) = (self.state.clone(), self.server.clone());
        crate::ui::modals::manage::open_delete_role(
            window,
            cx,
            &self.state,
            &self.server,
            &self.role,
            move |_, cx| {
                navigate(&state, &server, "roles", cx);
            },
        );
    }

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
                    this.colour = Some(value);
                    cx.notify();
                });
                gpui_component::WindowExt::close_dialog(window, cx);
            },
        );
        if !current.is_empty() {
            dialog.update(cx, |d, cx| d.set_value(current, window, cx));
        }
    }

    /// `RoleColourPicker`: the palette, "Custom colour" and "Default", and
    /// how the name looks on a light and a dark background.
    fn colour_picker(&self, p: &crate::theme::Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let current = self.colour.as_ref().map(|c| c.to_lowercase());
        let custom = current
            .as_ref()
            .is_some_and(|c| !PALETTE.iter().flatten().any(|x| x == c));
        let mut grid = v_flex().gap(px(4.));
        for line in PALETTE {
            let mut r = hrow().gap(px(4.));
            for colour in line {
                let selected = current.as_deref() == Some(colour);
                let hsla = crate::ui::chat::css_colour(colour).unwrap_or(p.fg_muted);
                r = r.child(
                    div()
                        .id(SharedString::from(format!("swatch-{colour}")))
                        .size(px(36.))
                        .rounded(if selected { px(10.) } else { px(18.) })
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
            p,
            "colour-custom",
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
            p,
            "colour-default",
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
        let selector = v_flex()
            .flex_none()
            .gap(px(8.))
            .child(parts::text(
                t("Role colour").into_owned(),
                14.,
                20.,
                FontWeight::MEDIUM,
                p.fg_primary,
            ))
            .child(grid)
            .child(hrow().w(px(436.)).gap(px(4.)).child(custom_btn).child(none));

        // the preview: the person editing, as they look with this role
        let s = self.state.read(cx);
        let me = s.store.me.clone().unwrap_or_default();
        let pic = crate::ui::avatar::user_avatar(s, &me, None);
        let shown = {
            let n = self.name_value(cx);
            if n.trim().is_empty() {
                t("Role name").into_owned()
            } else {
                n.trim().to_owned()
            }
        };
        // the name in this role's name style (proposal 0052), as members
        // with it show in the server; a style without colours takes the
        // role colour
        let role_inks = self
            .colour
            .as_deref()
            .map(crate::ui::chat::css_colours)
            .unwrap_or_default();
        let look = crate::ui::profile::name_style::NameLook::of_value(&self.style_value(cx))
            .with_role_inks(&role_inks);
        let preview = |bg: Hsla, fg: Hsla, outline: Hsla| {
            v_flex()
                .min_h(px(72.))
                .justify_center()
                .py(px(8.))
                .px(px(12.))
                .rounded(px(10.))
                .border_1()
                .border_color(outline)
                .bg(bg)
                .child(
                    hrow()
                        .items_center()
                        .gap(px(12.))
                        .child(
                            div()
                                .flex_none()
                                .size(px(36.))
                                .rounded_full()
                                .overflow_hidden()
                                .child(crate::ui::avatar::avatar(pic.clone(), 36., p, None)),
                        )
                        .child(
                            v_flex()
                                .min_w_0()
                                .child(div().min_w_0().overflow_hidden().map(crate::ui::profile::name_style::room).child(
                                    crate::ui::profile::name_style::styled_name(
                                        shown.clone(),
                                        look.clone(),
                                        14.,
                                        20.,
                                        FontWeight::MEDIUM,
                                        colour_hsla.unwrap_or(fg),
                                    ),
                                ))
                                .child(
                                    div()
                                        .text_size(px(15.))
                                        .text_color(fg)
                                        .child(t("Zrzur rocks!").into_owned()),
                                ),
                        ),
                )
        };
        let light = preview(
            gpui::rgb(0xFFFFFF).into(),
            gpui::rgb(0x1B1C24).into(),
            gpui::rgb(0xC9C9D4).into(),
        );
        let dark = preview(
            gpui::rgb(0x0E0F17).into(),
            gpui::rgb(0xE6E6EE).into(),
            gpui::rgb(0x45475A).into(),
        );
        let previews = v_flex()
            .w(px(220.))
            .flex_none()
            .gap(px(8.))
            .child(parts::text(
                t("Preview").into_owned(),
                14.,
                20.,
                FontWeight::MEDIUM,
                p.fg_primary,
            ))
            .child(light)
            .child(dark);
        hrow()
            .w_full()
            .flex_wrap()
            .items_start()
            .gap(px(15.))
            .child(selector)
            .child(previews)
    }

    /// `LinkedRoleRow`: which linked account members need to take the role.
    fn linked_row(&self, p: &crate::theme::Palette, cx: &mut Context<Self>) -> parts::Row {
        let current = self.linked.clone().unwrap_or_default();
        let label = LINKED_SERVICES
            .iter()
            .find(|(id, _)| *id == current)
            .map(|(_, n)| n.to_string())
            .unwrap_or_else(|| t("Off").into_owned());
        let page = cx.entity().downgrade();
        let menu = move |mut menu: SelectMenu, _: &mut Window, _: &mut gpui::App| {
            for (id, name) in std::iter::once(("", t("Off").into_owned()))
                .chain(LINKED_SERVICES.iter().map(|(id, n)| (*id, n.to_string())))
            {
                let page = page.clone();
                menu = menu.item(SelectItem::new(name).on_click(move |_, _, cx| {
                    let _ = page.update(cx, |this, cx| this.set_linked(id.to_owned(), cx));
                }));
            }
            menu
        };
        let r = row("role-linked", t("Linked role").into_owned()).icon(L::Link);
        let r = match &self.linked_error {
            Some(e) => r.description_el(div().text_color(p.error).child(e.clone())),
            None => r.description(
                t("Members take this role themselves once they link an account on this service, and lose it when they unlink. Only for roles without moderator permissions.")
                    .into_owned(),
            ),
        };
        r.control(parts::select(p, "role-linked-select", label, 160., menu))
    }

    fn locked(&self, cx: &App) -> bool {
        let s = self.state.read(cx);
        let rank = s
            .store
            .servers
            .get(&self.server)
            .and_then(|v| v.roles.get(&self.role))
            .map(|r| r.rank)
            .unwrap_or(i64::MAX);
        rank <= my_ranking(s, &self.server)
    }
}

impl Render for ServerRoleEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        if self.locked(cx) {
            return page_stack()
                .child(
                    parts::section(self.stored_name.clone())
                        .row(
                            row("role-locked", t("You can't change this role").into_owned())
                                .icon(L::Lock)
                                .description(t("It is at or above your highest role. Only someone higher can change it.").into_owned()),
                        )
                        .render(&p),
                )
                .into_any_element();
        }

        // ------------------------------------------------ Role
        let name_field = field(
            &p,
            "role-name",
            Some(t("Role name").into_owned().into()),
            &self.name,
            Some(32),
            window,
            cx,
        );
        let picker_el = self.colour_picker(&p, cx);
        let role_sec = parts::section(t("Role").into_owned())
            .child(form_panel().child(name_field).child(picker_el))
            .render(&p);

        // ------------------------------------------------ Name style (proposal 0052)
        let ink = self.colour.as_deref().and_then(crate::ui::chat::css_colour);
        let form = self.look.update(cx, |l, cx| {
            l.ink = ink;
            l.name_form(cx)
        });
        let name_sec = parts::section(t("Name style").into_owned())
            .child(form_panel().child(form))
            .render(&p);

        // ------------------------------------------------ Display
        let has_icon = !matches!(self.icon, IconValue::Stored(None));
        let picture = match &self.icon {
            IconValue::Picked(path) => Some(
                img(path.clone())
                    .size_full()
                    .rounded(px(12.))
                    .into_any_element(),
            ),
            IconValue::Stored(Some(u)) => Some(
                img(SharedString::from(u.clone()))
                    .size_full()
                    .rounded(px(12.))
                    .into_any_element(),
            ),
            IconValue::Stored(None) => None,
        };
        let picker = div()
            .id("role-icon-picker")
            .relative()
            .flex_none()
            .size(px(56.))
            .rounded(px(12.))
            .bg(p.field)
            .border_1()
            .border_color(parts::field_border())
            .cursor_pointer()
            .flex()
            .items_center()
            .justify_center()
            .on_click(cx.listener(|this, _, window, cx| this.pick_icon(window, cx)))
            .map(|d| match picture {
                Some(pic) => d.child(pic),
                None => d.child(Icon::new(L::ImagePlus).size(px(24.)).text_color(p.fg_muted)),
            })
            .when(has_icon, |d| {
                d.child(
                    div()
                        .id("role-icon-remove")
                        .absolute()
                        .top(px(-6.))
                        .right(px(-6.))
                        .size(px(20.))
                        .rounded(px(6.)) // (lane buttons) no icon in a circle
                        .bg(crate::ui::frame::tok::danger_strong())
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            this.icon = IconValue::Stored(None);
                            cx.notify();
                        }))
                        .child(Icon::new(L::X).size(px(12.)).text_color(gpui::white())),
                )
            });
        let hoist = self.hoist;
        let entity = cx.entity().downgrade();
        let entity2 = entity.clone();
        let display = parts::section(t("Display").into_owned())
            .child(media_row(
                &p,
                picker,
                t("Role icon").into_owned(),
                Some(t("Shown next to members' names.").into_owned().into()),
            ))
            .row(
                row("role-hoist", t("Show members separately").into_owned())
                    .icon(L::List)
                    .description(
                        t("List members with this role in their own group in the member list.")
                            .into_owned(),
                    )
                    .on_click(move |_, cx| {
                        let _ = entity.update(cx, |this, cx| {
                            this.hoist = !this.hoist;
                            cx.notify();
                        });
                    })
                    .control(parts::toggle(
                        &p,
                        "role-hoist-toggle",
                        hoist,
                        move |on, _, cx| {
                            let _ = entity2.update(cx, |this, cx| {
                                this.hoist = on;
                                cx.notify();
                            });
                        },
                    )),
            )
            .render(&p);

        // ------------------------------------------------ permissions
        let form_dirty = self.form_dirty(cx);
        let can_save = self.form_can_save(cx);
        let form_pending = self.form_pending;
        let info = self.perms.info(self.state.read(cx));
        let saved_pending = self.perms.pending;
        self.perms.pending |= form_pending;
        let editor = self.perms.render(
            &p,
            info,
            "role-perms",
            |v: &mut Self| &mut v.perms,
            form_dirty,
            can_save,
            Some(t("Save changes").into_owned()),
            |this, window, cx| this.save(window, cx),
            |this, window, cx| this.reset(window, cx),
            cx,
        );
        self.perms.pending = saved_pending;

        // ------------------------------------------------ Manage
        let role_id = self.role.clone();
        let copy_id = role_id.clone();
        let manage = parts::section(t("Manage").into_owned())
            .row(view_as_row(
                &p,
                &self.state,
                &self.server,
                vec![self.role.clone()],
            ))
            .row(self.linked_row(&p, cx))
            .row(
                row("role-id", t("Role ID").into_owned())
                    .icon(L::IdCard)
                    .description_el(
                        div()
                            .font_family(crate::ui::reading::code_font())
                            .child(role_id),
                    )
                    .control(
                        parts::icon_button(
                            &p,
                            "role-id-copy",
                            L::Copy,
                            t("Copy").into_owned(),
                            Variant::Tonal,
                        )
                        .on_click(move |_, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(copy_id.clone()))
                        }),
                    ),
            )
            .row(
                row("role-delete", t("Delete role").into_owned())
                    .icon(L::Trash)
                    .danger(true)
                    .description(t("Members lose this role and its permissions.").into_owned())
                    .control(
                        parts::button(
                            &p,
                            "role-delete-btn",
                            t("Delete").into_owned(),
                            Variant::Danger,
                        )
                        .on_click(cx.listener(|this, _, window, cx| this.delete(window, cx))),
                    ),
            )
            .render(&p);

        page_stack()
            .child(role_sec)
            .child(name_sec)
            .child(display)
            .child(editor)
            .child(manage)
            .into_any_element()
    }
}

/// `ViewAsRoleRow`: closes settings and shows the server as members with
/// only these roles see it (no roles: @everyone).
fn view_as_row(
    p: &crate::theme::Palette,
    state: &Entity<AppState>,
    server: &str,
    roles: Vec<String>,
) -> parts::Row {
    let (state, server) = (state.clone(), server.to_owned());
    row("view-as-role", t("View server as this role").into_owned())
        .icon(L::Eye)
        .description(
            t("See the channels and actions members with this role have. Only your view changes.")
                .into_owned(),
        )
        .control(
            parts::icon_button(
                p,
                "view-as-role-btn",
                L::Eye,
                t("View as role").into_owned(),
                Variant::Tonal,
            )
            .on_click(move |_, _, cx| {
                layout::set_view_as(&server, roles.clone());
                let server = server.clone();
                state.update(cx, |s, cx| {
                    s.close_settings(cx);
                    s.navigate(Route::Server(server), cx);
                });
            }),
        )
}

/// `EveryoneRoleEditor`: @everyone's permissions and viewing the server as it.
pub struct EveryoneRoleEditor {
    state: Entity<AppState>,
    server: String,
    perms: PermEditor,
}

impl EveryoneRoleEditor {
    pub fn new(
        state: Entity<AppState>,
        server: String,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let perms = PermEditor::new(
            Target::ServerDefault {
                server: server.clone(),
            },
            state.read(cx),
        );
        cx.observe(&state, |this: &mut Self, _, cx| {
            let s = this.state.read(cx);
            this.perms.sync(s);
            cx.notify();
        })
        .detach();
        Self {
            state,
            server,
            perms,
        }
    }
}

impl Render for EveryoneRoleEditor {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let info = self.perms.info(self.state.read(cx));
        let editor = self.perms.render(
            &p,
            info,
            "everyone-perms",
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
        let manage = parts::section(t("Manage").into_owned())
            .row(view_as_row(&p, &self.state, &self.server, vec![]))
            .render(&p);
        page_stack().child(editor).child(manage)
    }
}

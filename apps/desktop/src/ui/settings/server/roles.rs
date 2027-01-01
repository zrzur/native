//! Roles, ported from the web's `pages.tsx` `RolesPage`,
//! `roles/ServerRoleOverview.tsx` (order, drag to reorder, the
//! masquerade notice, @everyone) and `modal/modals/CreateRole.tsx`.

use std::rc::Rc;

use gpui::{
    AppContext, Context, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    Render, SharedString, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder,
    px,
};
use gpui_component::{Icon, v_flex};
use gpui_kit_assets::IconName as L;
use zrzur_i18n::t;

use super::layout::{
    self, Need, anchor, bits, element_row, have, my_ranking, navigate, page_stack,
};
use crate::state::AppState;
use crate::ui::settings::parts::{self, Variant, hrow, row};
use crate::ui::{api_call, colors};

/// What is dragged: the role.
#[derive(Clone)]
struct DraggedRole {
    id: String,
    name: String,
}

impl Render for DraggedRole {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        div()
            .px(px(16.))
            .py(px(10.))
            .rounded(px(10.))
            .bg(p.card)
            .border_1()
            .border_color(parts::card_border())
            .shadow(parts::card_lift())
            .text_size(px(14.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(p.fg_primary)
            .child(self.name.clone())
    }
}

pub struct RolesPage {
    state: Entity<AppState>,
    server: String,
    /// The order just dropped, shown until the server's own comes back.
    moved: Option<Vec<String>>,
    saving_order: bool,
    turning_off: bool,
    /// "Keep it" on the masquerade notice (the web keeps it per device).
    notice_closed: bool,
}

/// `everyoneCanMasquerade`
fn everyone_can_masquerade(default: u64) -> bool {
    default & bits::MASQUERADE == bits::MASQUERADE
}

impl RolesPage {
    pub fn new(
        state: Entity<AppState>,
        server: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&state, |this: &mut Self, _, cx| {
            if !this.saving_order {
                this.moved = None;
            }
            cx.notify();
        })
        .detach();
        // debug: `role-create <name>` makes a role and opens it
        cx.subscribe_in(
            &state,
            window,
            |this, _, ev: &crate::state::StateEvent, window, cx| {
                if let crate::state::StateEvent::Dev(cmd) = ev {
                    match cmd.name.as_str() {
                        "role-create" => this.create_then(cmd.arg.clone(), None, window, cx),
                        "role-create-dialog" => this.open_create(window, cx),
                        _ => {}
                    }
                }
            },
        )
        .detach();
        Self {
            state,
            server,
            moved: None,
            saving_order: false,
            turning_off: false,
            notice_closed: false,
        }
    }

    /// `orderedRoles`, or the order just dropped.
    fn roles(&self, s: &AppState) -> Vec<(String, String, Option<String>, i64)> {
        let Some(sv) = s.store.servers.get(&self.server) else {
            return vec![];
        };
        let mut all: Vec<_> = sv
            .roles
            .iter()
            .map(|(id, r)| (id.clone(), r.name.clone(), r.colour.clone(), r.rank))
            .collect();
        all.sort_by(|a, b| a.3.cmp(&b.3).then(a.0.cmp(&b.0)));
        if let Some(order) = &self.moved {
            let placed: Vec<_> = order
                .iter()
                .filter_map(|id| all.iter().find(|r| &r.0 == id).cloned())
                .collect();
            if placed.len() == all.len() {
                return placed;
            }
        }
        all
    }

    /// `moveRole(from, to)`: sends the new order.
    fn move_role(&mut self, id: &str, to: usize, cx: &mut Context<Self>) {
        let s = self.state.read(cx);
        let ranking = my_ranking(s, &self.server);
        let list = self.roles(s);
        // never above a role you cannot move
        if list.get(to).is_some_and(|r| r.3 <= ranking) {
            return;
        }
        let mut ids: Vec<String> = list.into_iter().map(|r| r.0).collect();
        let Some(from) = ids.iter().position(|r| r == id) else {
            return;
        };
        if from == to {
            return;
        }
        let item = ids.remove(from);
        ids.insert(to.min(ids.len()), item);
        self.moved = Some(ids.clone());
        self.saving_order = true;
        cx.notify();
        let server = self.server.clone();
        api_call(
            &self.state,
            cx,
            move |api| async move { api.edit_role_ranks(&server, &ids).await },
            |this: &mut Self, r, cx| {
                this.saving_order = false;
                if let Err(e) = r {
                    this.moved = None;
                    this.state.update(cx, |s, cx| s.show_error(e, cx));
                }
                cx.notify();
            },
        );
    }

    /// The `create_role` modal (modals/manage.rs): a name, then the new
    /// role's page.
    fn open_create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (st, server) = (self.state.clone(), self.server.clone());
        crate::ui::modals::manage::open_create_role(
            window,
            cx,
            &self.state,
            &self.server,
            move |role, _, cx| {
                navigate(&st, &server, &format!("roles/{role}"), cx);
            },
        );
    }

    fn create_then(
        &mut self,
        name: String,
        dialog: Option<Entity<layout::Confirm>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let server = self.server.clone();
        let Ok(data) = serde_json::from_value::<zrzur_core::models::DataCreateRole>(
            serde_json::json!({ "name": name }),
        ) else {
            return;
        };
        let handle = window.window_handle();
        api_call(
            &self.state,
            cx,
            move |api| async move { api.create_role(&server, &data).await },
            move |this: &mut Self, r, cx| match r {
                Ok(role) => {
                    if dialog.is_some() {
                        let _ = handle.update(cx, |_, w, cx| {
                            gpui_component::WindowExt::close_dialog(w, cx)
                        });
                    }
                    navigate(&this.state, &this.server, &format!("roles/{}", role.id), cx);
                }
                Err(e) => match &dialog {
                    Some(d) => d.update(cx, |d, cx| d.finish(Some(e), cx)),
                    None => this.state.update(cx, |s, cx| s.show_error(e, cx)),
                },
            },
        );
    }

    /// Role name styles on or off for the server (proposal 0052):
    /// `role_name_styles_disabled` on `PATCH /servers/{id}`, sent as it is
    /// (the pinned models do not know the field yet)
    fn set_role_styles(&mut self, on: bool, cx: &mut Context<Self>) {
        let server = self.server.clone();
        zrzur_core::role_name_style::set_switched_off(&server, !on);
        cx.notify();
        let body = serde_json::json!({ "role_name_styles_disabled": !on });
        api_call(
            &self.state,
            cx,
            move |api| async move {
                api.patch::<serde_json::Value>(&format!("/servers/{server}"), &body)
                    .await
            },
            move |this: &mut Self, r, cx| {
                if let Err(e) = r {
                    zrzur_core::role_name_style::set_switched_off(&this.server, on);
                    this.state.update(cx, |s, cx| s.show_error(e, cx));
                }
                cx.notify();
            },
        );
    }

    fn turn_off_masquerade(&mut self, cx: &mut Context<Self>) {
        let s = self.state.read(cx);
        let Some(default) = s
            .store
            .servers
            .get(&self.server)
            .map(|v| v.default_permissions as u64)
        else {
            return;
        };
        let server = self.server.clone();
        self.turning_off = true;
        cx.notify();
        api_call(
            &self.state,
            cx,
            move |api| async move {
                api.set_default_permissions(&server, default & !bits::MASQUERADE)
                    .await
            },
            |this: &mut Self, r, cx| {
                this.turning_off = false;
                if let Err(e) = r {
                    this.state.update(cx, |s, cx| s.show_error(e, cx));
                }
                cx.notify();
            },
        );
    }
}

impl Render for RolesPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let s = self.state.read(cx);
        let roles = self.roles(s);
        let ranking = my_ranking(s, &self.server);
        let default = s
            .store
            .servers
            .get(&self.server)
            .map(|v| v.default_permissions as u64)
            .unwrap_or(0);
        let needs = if have(s, &self.server, bits::MANAGE_PERMISSIONS) {
            None
        } else {
            layout::missing(s, &self.server, Need::ManageRole)
        };
        let show_notice = !self.notice_closed
            && have(s, &self.server, bits::MANAGE_ROLE)
            && everyone_can_masquerade(default);
        let files = s.config.as_ref().and_then(|c| c.files_url());

        // ------------------------------------------------ Order
        let description = if self.saving_order {
            t("Saving the new order…").into_owned()
        } else {
            t("Drag to reorder. Roles higher in the list rank above lower ones.").into_owned()
        };
        let create = parts::icon_button(
            &p,
            "role-create",
            L::Plus,
            t("Create role").into_owned(),
            Variant::Filled,
        )
        .on_click(cx.listener(|this, _, window, cx| this.open_create(window, cx)));
        let mut order = parts::section(t("Order").into_owned())
            .description(description)
            .aside(create);
        if roles.is_empty() {
            // no roles: the picture stands on the page, not in a box
            order = order.bare().child(
                v_flex()
                    .w_full()
                    .items_center()
                    .gap(px(8.))
                    .pt(px(24.))
                    .pb(px(32.))
                    .px(px(16.))
                    .child(
                        Icon::new(L::Key)
                            .size(px(48.))
                            .text_color(p.fg_muted)
                            .mb(px(8.)),
                    )
                    .child(
                        parts::text(
                            t("No roles yet").into_owned(),
                            20.,
                            28.,
                            FontWeight::BOLD,
                            p.header_primary,
                        )
                        .text_center(),
                    )
                    .child(
                        parts::text(
                            t("Roles group members and give them permissions and a colour.")
                                .into_owned(),
                            14.,
                            22.,
                            FontWeight::NORMAL,
                            p.fg_secondary,
                        )
                        .max_w(px(380.))
                        .mb(px(12.))
                        .text_center(),
                    ),
            );
        } else {
            for (index, (id, name, colour, rank)) in roles.iter().cloned().enumerate() {
                let locked = rank <= ranking;
                let colour_hsla = colour.as_deref().and_then(crate::ui::chat::css_colour);
                let handle = div()
                    .size(px(24.))
                    .m(px(-4.))
                    .rounded(px(6.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        Icon::new(if locked { L::Lock } else { L::GripVertical })
                            .size(px(16.))
                            .text_color(parts::icon_muted()),
                    );
                let marker = hrow().gap(px(6.)).items_center().child(handle).child(
                    div()
                        .flex_none()
                        .size(px(12.))
                        .rounded_full()
                        .bg(colour_hsla.unwrap_or(p.fg_muted)),
                );
                let icon_url = s
                    .store
                    .servers
                    .get(&self.server)
                    .and_then(|v| v.roles.get(&id))
                    .and_then(|r| r.icon.as_ref())
                    .and_then(|f| {
                        files
                            .as_ref()
                            .map(|b| format!("{}/{}/{}", b.trim_end_matches('/'), f.tag, f.id))
                    });
                let title = hrow()
                    .gap(px(8.))
                    .items_center()
                    .child(
                        div()
                            .text_size(px(14.))
                            .line_height(px(20.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(colour_hsla.unwrap_or(p.fg_primary))
                            .child(name.clone()),
                    )
                    .when_some(icon_url, |d, u| {
                        d.child(
                            gpui::img(SharedString::from(u))
                                .size(px(20.))
                                .rounded(px(6.)),
                        )
                    });
                let on_click: Option<Rc<dyn Fn(&mut Window, &mut gpui::App)>> = if locked {
                    None
                } else {
                    let (state, server, rid) =
                        (self.state.clone(), self.server.clone(), id.clone());
                    Some(Rc::new(move |_, cx| {
                        navigate(&state, &server, &format!("roles/{rid}"), cx)
                    }))
                };
                let row_el = element_row(
                    &p,
                    SharedString::from(format!("role-{id}")),
                    Some(marker.into_any_element()),
                    title.into_any_element(),
                    locked.then(|| {
                        t("At or above your highest role: only someone higher can change it.")
                            .into_owned()
                            .into()
                    }),
                    !locked,
                    on_click,
                );
                // the first and last row take the panel's corners (hover fill)
                let row_el = parts::panel_corners(row_el, index == 0, index + 1 == roles.len());
                let drag = DraggedRole {
                    id: id.clone(),
                    name: name.clone(),
                };
                let line = p.accent;
                let item = div()
                    .id(SharedString::from(format!("role-drag-{id}")))
                    .w_full()
                    .when(!locked, |d| {
                        d.on_drag(drag, |d, _, _, cx| cx.new(|_| d.clone()))
                            .drag_over::<DraggedRole>(move |d, _, _, _| {
                                d.border_t_2().border_color(line)
                            })
                            .on_drop(cx.listener(move |this, dragged: &DraggedRole, _, cx| {
                                this.move_role(&dragged.id, index, cx)
                            }))
                    })
                    .child(row_el);
                order = order.child(item);
            }
        }

        // ------------------------------------------------ Default permissions
        let mut defaults = parts::section(t("Default permissions").into_owned());
        if show_notice {
            let busy = self.turning_off;
            defaults = defaults.row(
                row("masquerade-notice", t("Everyone can post under another name").into_owned())
                    .icon(L::CircleAlert)
                    .description(
                        t("Members can send messages with any name and picture, for example “Admin”. Turn this off unless your server needs it; you can still give it to a role.")
                            .into_owned(),
                    )
                    .control(
                        hrow()
                            .gap(px(8.))
                            .flex_wrap()
                            .child(parts::button(&p, "masquerade-keep", t("Keep it").into_owned(), Variant::Text).when(busy, |d| d.opacity(0.5)).on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.notice_closed = true;
                                    cx.notify();
                                }),
                            ))
                            .child(
                                parts::button(&p, "masquerade-off", t("Turn off").into_owned(), Variant::Filled)
                                    .when(busy, |d| d.opacity(0.5))
                                    .on_click(cx.listener(|this, _, _, cx| this.turn_off_masquerade(cx))),
                            ),
                    ),
            );
        }
        let (state, server) = (self.state.clone(), self.server.clone());
        defaults = defaults.row(
            row("role-everyone", t("Everyone").into_owned())
                .icon(L::Users)
                .description(t("What every member can do before any role is added.").into_owned())
                .navigational()
                .on_click(move |_, cx| navigate(&state, &server, "roles/default", cx)),
        );

        // ------------------------------------------------ Name styles (proposal 0052)
        let styles_on = !zrzur_core::role_name_style::switched_off(&self.server);
        let can_switch = have(s, &self.server, bits::MANAGE_SERVER);
        let entity = cx.entity().downgrade();
        let entity2 = entity.clone();
        let mut styles_row = row("role-name-styles", t("Role name styles").into_owned())
            .icon(L::Type)
            .description(
                t("Members show the name style of their highest role that has one, instead of their own. Off: everyone shows their own.")
                    .into_owned(),
            )
            .control(parts::toggle(&p, "role-name-styles-toggle", styles_on, move |on, _, cx| {
                if can_switch {
                    let _ = entity2.update(cx, |this, cx| this.set_role_styles(on, cx));
                }
            }));
        if can_switch {
            styles_row = styles_row.on_click(move |_, cx| {
                let _ = entity.update(cx, |this, cx| this.set_role_styles(!styles_on, cx));
            });
        }
        let styles = parts::section(t("Name style").into_owned()).row(styles_row);

        page_stack().child(anchor(
            &p,
            "roles",
            None,
            None,
            needs,
            v_flex()
                .w_full()
                .gap(px(32.))
                .child(order.render(&p))
                .child(styles.render(&p))
                .child(defaults.render(&p)),
        ))
    }
}

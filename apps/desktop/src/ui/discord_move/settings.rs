//! (lane dmove) Server settings › Discord, the owner's page, ported from
//! the web's `settings/server/DiscordMoveSettings.tsx`: where the server
//! came from, and the roles members get back when they link Discord
//! (`GET/PATCH /servers/<id>/discord_roles`). A server that was not moved
//! offers the move instead.
//!
//! Listed for the owner when the move is open or the server has
//! `moved_from` (read on its own: `super::moved_from`).

use gpui::{
    Context, Entity, FontWeight, IntoElement, ParentElement, Render, SharedString,
    StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px,
};
use gpui_component::v_flex;
use zrzur_core::types::discord_move::{DataDiscordRolesEdit, DiscordRolesSettings};
use zrzur_i18n::t;

use crate::state::AppState;
use crate::ui::home_kit::tok;
use crate::ui::kit::icon::icon;
use crate::ui::settings::parts::{self, Variant};
use crate::ui::{colors, tf};

enum Load {
    Loading,
    Ready(DiscordRolesSettings),
    /// not moved from Discord (`NotFound`)
    NotMoved,
}

pub struct DiscordSettingsPage {
    state: Entity<AppState>,
    server: String,
    load: Load,
    busy: bool,
    error: Option<String>,
}

/// Is the page listed for this server: the owner's, where the move is
/// open or the server was moved (`server.movedFrom`)?
pub fn listed(s: &AppState, server: &str) -> bool {
    let open = s
        .config
        .as_ref()
        .is_some_and(|c| c.features.get("discord_move").and_then(|v| v.as_bool()) == Some(true));
    (open || super::moved_from(server).is_some())
        && crate::ui::settings::server::layout::is_owner(s, server)
}

impl DiscordSettingsPage {
    pub fn new(
        state: Entity<AppState>,
        server: String,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut this = Self {
            state,
            server,
            load: Load::Loading,
            busy: false,
            error: None,
        };
        this.fetch(None, cx);
        this
    }

    fn fetch(&mut self, edit: Option<DataDiscordRolesEdit>, cx: &mut Context<Self>) {
        let Some(api) = self.state.read(cx).api.clone() else {
            return;
        };
        if self.busy {
            return;
        }
        let is_edit = edit.is_some();
        self.busy = is_edit;
        self.error = None;
        let server = self.server.clone();
        cx.spawn(async move |this, cx| {
            let r = crate::runtime::run(async move {
                match edit {
                    Some(e) => api.edit_discord_roles(&server, &e).await,
                    None => api.discord_roles(&server).await,
                }
            })
            .await;
            let _ = this.update(cx, |m, cx| {
                m.busy = false;
                match r {
                    Ok(Ok(v)) => m.load = Load::Ready(v),
                    Ok(Err(e)) => {
                        let f = super::flow::fault_of(&e);
                        if f.kind == super::flow::Failure::NotFound && !is_edit {
                            m.load = Load::NotMoved;
                        } else {
                            m.error = Some(f.text);
                        }
                    }
                    Err(e) => m.error = Some(e.to_string()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn save(&mut self, edit: DataDiscordRolesEdit, cx: &mut Context<Self>) {
        self.fetch(Some(edit), cx);
        cx.notify();
    }
}

impl Render for DiscordSettingsPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let open = super::available(&self.state, cx);
        let carry_open = super::carry_over_open(&self.state, cx);
        let busy = self.busy;
        let weak = cx.entity().downgrade();
        let body = match &self.load {
            Load::Loading => div()
                .w_full()
                .h(px(120.))
                .flex()
                .items_center()
                .justify_center()
                .child(crate::ui::kit::progress::spinner(
                    "dm-settings-loading",
                    28.,
                    tok::accent(),
                    cx,
                ))
                .into_any_element(),
            Load::NotMoved => {
                let state = self.state.clone();
                parts::section(t("Move a server from Discord").into_owned())
                    .description(
                        t("Sign in with Discord and Zrzur builds your Discord server here as a new server: channels, roles, emoji and more.")
                            .into_owned(),
                    )
                    .row(
                        parts::row("dm-settings-move", t("Move from Discord").into_owned())
                            .icon_el(icon("sign-in", 20., tok::icon_neutral()))
                            .navigational()
                            .disabled(!open)
                            .on_click(move |window, cx| {
                                state.update(cx, |s, cx| s.close_settings(cx));
                                super::open(window, cx, &state, None);
                            }),
                    )
                    .render(&p)
            }
            Load::Ready(v) => {
                let mut col = v_flex().w_full().gap(px(24.));
                let mut origin = parts::row(
                    "dm-settings-origin",
                    tf(
                        "Moved from {0} on Discord",
                        &[crate::ui::arg(format!("\u{2068}{}\u{2069}", v.guild_name))],
                    ),
                )
                .icon_el(icon("sign-in", 20., tok::icon_neutral()))
                .description(
                    if v.verified_owner {
                        t("Moved by the owner of that server.")
                    } else {
                        t("Moved by an administrator of that server.")
                    }
                    .into_owned(),
                );
                if v.verified_owner {
                    origin = origin.control(parts::status(
                        &p,
                        t("Owner").into_owned(),
                        Some(tok::success()),
                    ));
                }
                col = col.child(parts::untitled().row(origin).render(&p));

                let carry_on = v.carry_over && carry_open;
                let (w1, w2) = (weak.clone(), weak.clone());
                let now = v.carry_over;
                let mut roles = parts::section(t("Member roles").into_owned())
                    .description(format!(
                        "{} {}",
                        t("When a member links Discord in Settings › Connections, they get the roles they held there. Roles with control of the server are never given this way. Roles already given stay."),
                        t("Roles that can moderate (kick, ban, manage messages and the like) stay off unless you switch them on.")
                    ))
                    .row(
                        parts::row("dm-settings-carry", t("Give members their roles back").into_owned())
                            .icon_el(icon("key", 20., tok::icon_neutral()))
                            .disabled(busy || !carry_open)
                            .on_click(move |_, cx| {
                                let _ = w1.update(cx, |m, cx| {
                                    m.save(DataDiscordRolesEdit { carry_over: Some(!now), ..Default::default() }, cx)
                                });
                            })
                            .control(parts::toggle(&p, "dm-settings-carry-t", carry_on, move |on, _, cx| {
                                let _ = w2.update(cx, |m, cx| {
                                    m.save(DataDiscordRolesEdit { carry_over: Some(on), ..Default::default() }, cx)
                                });
                            })),
                    );
                if v.carry_over && carry_open {
                    // (v1.3) carry-over has an end: 30 days after the move unless changed here
                    let (w1, w2) = (weak.clone(), weak.clone());
                    let title = match (
                        v.carry_open,
                        v.carry_until.as_deref().and_then(super::long_date),
                    ) {
                        (true, Some(day)) => {
                            tf("Roles are given until {0}.", &[crate::ui::arg(day)])
                        }
                        (true, None) => t("Give members their roles back").into_owned(),
                        (false, _) => {
                            t("Carry-over has ended: members no longer get roles.").into_owned()
                        }
                    };
                    let mut buttons = crate::ui::kit::hrow().gap(px(8.)).child(
                        parts::row_button(
                            &p,
                            "dm-settings-keep",
                            t("Keep open 30 days from today").into_owned(),
                            Variant::Outlined,
                        )
                        .when(busy, |b| b.opacity(0.5))
                        .on_click(move |_, _, cx| {
                            let _ = w1.update(cx, |m, cx| {
                                m.save(
                                    DataDiscordRolesEdit {
                                        carry_days: Some(30),
                                        ..Default::default()
                                    },
                                    cx,
                                )
                            });
                        }),
                    );
                    if v.carry_open {
                        buttons = buttons.child(
                            parts::row_button(
                                &p,
                                "dm-settings-end",
                                t("End now").into_owned(),
                                Variant::Outlined,
                            )
                            .when(busy, |b| b.opacity(0.5))
                            .on_click(move |_, _, cx| {
                                let _ = w2.update(cx, |m, cx| {
                                    m.save(
                                        DataDiscordRolesEdit {
                                            carry_days: Some(0),
                                            ..Default::default()
                                        },
                                        cx,
                                    )
                                });
                            }),
                        );
                    }
                    roles = roles.row(
                        parts::row("dm-settings-until", title)
                            .icon_el(icon("calendar", 20., tok::icon_neutral()))
                            .control(buttons),
                    );
                }
                if carry_on {
                    let s = self.state.read(cx);
                    for r in &v.roles {
                        let colour = s
                            .store
                            .servers
                            .get(&self.server)
                            .and_then(|sv| sv.roles.get(&r.role))
                            .and_then(|role| role.colour.as_deref())
                            .and_then(crate::ui::chat::css_colour)
                            .unwrap_or(tok::fg_muted());
                        let (w1, w2, role, carry) =
                            (weak.clone(), weak.clone(), r.role.clone(), r.carry);
                        let role2 = role.clone();
                        let mut row = parts::row(
                            SharedString::from(format!("dm-settings-role-{}", r.role)),
                            format!("\u{2068}{}\u{2069}", r.name),
                        )
                        .icon_el(div().size(px(12.)).rounded_full().bg(colour))
                        .disabled(busy || r.held_back)
                        .on_click(move |_, cx| {
                            let mut edit = DataDiscordRolesEdit::default();
                            edit.roles.insert(role.clone(), !carry);
                            let _ = w1.update(cx, |m, cx| m.save(edit, cx));
                        })
                        .control(parts::toggle(
                            &p,
                            SharedString::from(format!("dm-settings-role-t-{}", r.role)),
                            r.carry && !r.held_back,
                            move |on, _, cx| {
                                let mut edit = DataDiscordRolesEdit::default();
                                edit.roles.insert(role2.clone(), on);
                                let _ = w2.update(cx, |m, cx| m.save(edit, cx));
                            },
                        ));
                        if r.held_back {
                            row = row.secondary(parts::status(
                                &p,
                                t("Never given").into_owned(),
                                Some(tok::warning()),
                            ));
                        } else if r.moderation {
                            row = row.secondary(parts::status(
                                &p,
                                t("Moderation").into_owned(),
                                None,
                            ));
                        }
                        roles = roles.row(row);
                    }
                }
                col.child(roles.render(&p)).into_any_element()
            }
        };
        let error = self.error.clone();
        v_flex()
            .w_full()
            .gap(px(24.))
            .child(body)
            .when_some(error, |d, e| {
                d.child(
                    v_flex()
                        .w_full()
                        .gap(px(8.))
                        .p(px(12.))
                        .rounded(px(crate::ui::modals::frame::box_radius()))
                        .bg(crate::ui::modals::frame::box_bg())
                        .border_1()
                        .border_color(crate::ui::modals::frame::box_border())
                        .text_size(px(13.))
                        .text_color(tok::danger())
                        .font_weight(FontWeight::NORMAL)
                        .child(crate::ui::dir_text::says_wrap(e))
                        .child(
                            div().child(
                                parts::button(
                                    &p,
                                    "dm-settings-ok",
                                    t("OK").into_owned(),
                                    Variant::Outlined,
                                )
                                .on_click(cx.listener(
                                    |m, _, _, cx| {
                                        m.error = None;
                                        cx.notify();
                                    },
                                )),
                            ),
                        ),
                )
            })
    }
}

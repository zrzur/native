//! Server settings → Channels (and Voice rooms), ported from the web's
//! `server/channels/ChannelsSettings.tsx`: every channel in its category,
//! with the controls people change most (slow mode, room size) right on
//! the row, and full settings one click away.

use gpui::{
    Context, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement, Render,
    SharedString, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder, px,
};
use gpui_component::{Sizable, tooltip::Tooltip, v_flex};
use gpui_kit_assets::IconName as L;
use serde_json::json;
use zrzur_core::models as v0;
use zrzur_i18n::t;

use super::channel::{self, choose, duration, have};
use super::layout::{bits, page_stack};
use crate::state::AppState;
use crate::ui::settings::parts::{self, Variant, hrow, row, text};
use crate::ui::{api_call, arg, colors, tf};

/// Slow mode steps in seconds (0 = off), the same scale as channel settings.
const SLOWMODE: [u64; 11] = [0, 5, 10, 30, 60, 300, 600, 1800, 3600, 7200, 21600];
/// Voice room sizes (0 = no limit), up to the room size slider's maximum.
const LIMITS: [u64; 11] = [0, 2, 3, 4, 5, 8, 10, 15, 20, 25, 99];

/// `withCurrent`: the steps plus a value set elsewhere, so a select never shows blank.
fn with_current(steps: &[u64], current: u64) -> Vec<u64> {
    let mut v = steps.to_vec();
    if !v.contains(&current) {
        v.push(current);
        v.sort();
    }
    v
}

pub struct ChannelsPage {
    state: Entity<AppState>,
    server: String,
    /// "Voice rooms": only voice channels.
    voice: bool,
    saving: Option<String>,
}

impl ChannelsPage {
    pub fn new(
        state: Entity<AppState>,
        server: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::make(state, server, false, window, cx)
    }

    /// `ChannelsSettings voice`: the voice rooms only.
    pub fn voice(
        state: Entity<AppState>,
        server: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::make(state, server, true, window, cx)
    }

    fn make(
        state: Entity<AppState>,
        server: String,
        voice: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        // debug: `channels-slowmode <channel> <s>`, `channels-limit <channel> <n>`,
        // `channels-new`, `channels-new-category`, `channels-open <id>`
        cx.subscribe_in(
            &state,
            window,
            |this: &mut Self, _, ev: &crate::state::StateEvent, window, cx| {
                if let crate::state::StateEvent::Dev(cmd) = ev {
                    let mut args = cmd.arg.split_whitespace();
                    match cmd.name.as_str() {
                        "channels-slowmode" => {
                            if let (Some(c), Some(n)) =
                                (args.next(), args.next().and_then(|v| v.parse::<u64>().ok()))
                            {
                                this.edit(c.to_owned(), json!({ "slowmode": n }), cx);
                            }
                        }
                        "channels-limit" => {
                            if let (Some(c), Some(n)) =
                                (args.next(), args.next().and_then(|v| v.parse::<u64>().ok()))
                            {
                                this.edit(c.to_owned(), json!({ "voice": { "max_users": n } }), cx);
                            }
                        }
                        "channels-new" => {
                            let state = this.state.clone();
                            crate::ui::modals::create_channel(
                                window,
                                cx,
                                &state,
                                &this.server,
                                None,
                            );
                        }
                        "channels-new-category" => {
                            let state = this.state.clone();
                            crate::ui::modals::manage::open_create_category(
                                window,
                                cx,
                                &state,
                                &this.server,
                            );
                        }
                        "channels-open" => channel::go(&this.state, &cmd.arg, "overview", cx),
                        _ => {}
                    }
                }
            },
        )
        .detach();
        Self {
            state,
            server,
            voice,
            saving: None,
        }
    }

    /// `edit(channel, changes)`: `PATCH /channels/{id}`; a failure shows as an error.
    fn edit(&mut self, channel: String, body: serde_json::Value, cx: &mut Context<Self>) {
        if self.saving.is_some() {
            return;
        }
        self.saving = Some(channel.clone());
        cx.notify();
        api_call(
            &self.state,
            cx,
            move |api| async move {
                api.patch::<serde_json::Value>(
                    &format!("/channels/{}", zrzur_core::api::seg(&channel)),
                    &body,
                )
                .await
            },
            |this: &mut Self, r, cx| {
                this.saving = None;
                if let Err(e) = r {
                    this.state.update(cx, |s, cx| s.show_error(e, cx));
                }
                cx.notify();
            },
        );
    }
}

/// `limit(n)`: "No limit", or "# people".
fn limit(n: u64) -> String {
    if n == 0 {
        t("No limit").into_owned()
    } else {
        tf(
            "{0, plural, one {# person} other {# people}}",
            &[(n as i64).into()],
        )
    }
}

/// A square tool button of the row and the section (`Tools`).
fn tool(
    p: &crate::theme::Palette,
    id: SharedString,
    icon: L,
    label: String,
    _danger: bool,
) -> gpui::Stateful<gpui::Div> {
    // toolbar_button has its own hover; a second `.hover` panics in gpui
    parts::toolbar_button(p, id, icon, 18.)
        .size(px(36.))
        .tooltip(move |window, cx| Tooltip::new(label.clone()).build(window, cx))
}

impl Render for ChannelsPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let weak = cx.entity().downgrade();
        let state = self.state.clone();
        let s = state.read(cx);
        let Some(server) = s.store.servers.get(&self.server).cloned() else {
            return div().into_any_element();
        };
        let can_manage = zrzur_core::permissions::Perms::new(&s.store).server(&self.server)
            & bits::MANAGE_CHANNEL
            == bits::MANAGE_CHANNEL;
        let is_voice = |id: &str| {
            matches!(
                s.store.channels.get(id),
                Some(v0::Channel::TextChannel { voice: Some(_), .. })
            )
        };
        let in_room = |id: &str| s.store.voice.get(id).map(|v| v.len()).unwrap_or(0);
        let all: Vec<&String> = server
            .channels
            .iter()
            .filter(|id| s.store.channels.contains_key(*id))
            .collect();

        // ------------------------------------------------ the four numbers
        let stat = |n: usize, label: String, first: bool| {
            v_flex()
                .flex_1()
                .min_w_0()
                .gap(px(2.))
                .p(px(16.))
                .when(!first, |d| {
                    if crate::ui::is_rtl() {
                        d.border_r_1()
                    } else {
                        d.border_l_1()
                    }
                    .border_color(gpui::white().opacity(0.06))
                })
                .child(text(
                    n.to_string(),
                    22.,
                    28.,
                    FontWeight::BOLD,
                    p.fg_primary,
                ))
                .child(text(label, 13., 18., FontWeight::NORMAL, p.fg_muted))
        };
        let stats = hrow()
            .w_full()
            .child(stat(
                all.iter().filter(|id| !is_voice(id)).count(),
                t("Text channels").into_owned(),
                true,
            ))
            .child(stat(
                all.iter().filter(|id| is_voice(id)).count(),
                t("Voice rooms").into_owned(),
                false,
            ))
            .child(stat(
                server.categories.as_ref().map(|c| c.len()).unwrap_or(0),
                t("Categories").into_owned(),
                false,
            ))
            .child(stat(
                all.iter()
                    .filter(|id| is_voice(id))
                    .map(|id| in_room(id))
                    .sum(),
                t("In voice now").into_owned(),
                false,
            ));
        let mut top = if self.voice {
            parts::section(t("Voice channels").into_owned()).description(
                t("How many people fit in each room and who is talking right now.").into_owned(),
            )
        } else {
            parts::untitled()
        };
        if can_manage {
            let mut actions = hrow().gap(px(8.)).flex_wrap();
            if !self.voice {
                let (st, sv) = (state.clone(), self.server.clone());
                actions = actions.child(
                    parts::button(
                        &p,
                        "channels-new-category",
                        t("New category").into_owned(),
                        Variant::Filled,
                    )
                    .gap(px(6.))
                    .child(gpui_component::Icon::new(L::FolderPlus).small())
                    .on_click(move |_, window, cx| {
                        crate::ui::modals::manage::open_create_category(window, cx, &st, &sv);
                    }),
                );
            }
            let (st, sv) = (state.clone(), self.server.clone());
            actions = actions.child(
                parts::button(
                    &p,
                    "channels-new-channel",
                    if self.voice {
                        t("New voice room")
                    } else {
                        t("New channel")
                    }
                    .into_owned(),
                    Variant::Filled,
                )
                .gap(px(6.))
                .child(gpui_component::Icon::new(L::Plus).small())
                .on_click(move |_, window, cx| {
                    crate::ui::modals::create_channel(window, cx, &st, &sv, None);
                }),
            );
            top = top.aside(actions);
        }
        let mut col = page_stack().child(top.child(stats).render(&p));

        // ------------------------------------------------ per category
        for (cat, list) in s.store.server_layout(&server) {
            let list: Vec<String> = list
                .into_iter()
                .filter(|id| !self.voice || is_voice(id))
                .collect();
            // an empty group of channels without a category is left out
            if list.is_empty() && (self.voice || cat.is_none()) {
                continue;
            }
            let mut sec = match &cat {
                Some((_, title)) => parts::section(title.clone()),
                None => parts::untitled(),
            };
            if can_manage {
                let cat_id = cat.as_ref().map(|c| c.0.clone());
                let key = cat_id.clone().unwrap_or_else(|| "default".into());
                let (st, sv, c) = (state.clone(), self.server.clone(), cat_id.clone());
                let mut tools = hrow().gap(px(4.)).child(
                    tool(
                        &p,
                        SharedString::from(format!("category-add-{key}")),
                        L::Plus,
                        t("Add a channel here").into_owned(),
                        false,
                    )
                    .on_click(move |_, window, cx| {
                        crate::ui::modals::create_channel(window, cx, &st, &sv, c.clone());
                    }),
                );
                if let Some(id) = cat_id {
                    let (st, cid) = (state.clone(), id.clone());
                    let (st2, sv2, cid2) = (state.clone(), self.server.clone(), id.clone());
                    tools = tools
                        .child(
                            tool(
                                &p,
                                SharedString::from(format!("category-settings-{id}")),
                                L::Settings,
                                t("Category settings").into_owned(),
                                false,
                            )
                            .on_click(move |_, _, cx| channel::go(&st, &cid, "overview", cx)),
                        )
                        .child(
                            tool(
                                &p,
                                SharedString::from(format!("category-delete-{id}")),
                                L::Trash,
                                t("Delete category").into_owned(),
                                true,
                            )
                            .on_click(move |_, window, cx| {
                                channel::category::delete(window, cx, &st2, &sv2, &cid2, None);
                            }),
                        );
                }
                sec = sec.aside(tools);
            }
            if list.is_empty() {
                sec = sec.row(
                    row(
                        SharedString::from(format!(
                            "category-empty-{}",
                            cat.as_ref().map(|c| c.0.as_str()).unwrap_or("")
                        )),
                        t("No channels yet").into_owned(),
                    )
                    .icon(L::Folder)
                    .description(t("Use + to add the first one to this category.").into_owned()),
                );
            }
            for id in list {
                let Some(v0::Channel::TextChannel {
                    name,
                    description,
                    nsfw,
                    announcement,
                    slowmode,
                    voice,
                    ..
                }) = s.store.channels.get(&id)
                else {
                    continue;
                };
                let editable = have(s, &id, bits::MANAGE_CHANNEL);
                // what a row says about its channel under the name
                let mut summary: Vec<String> = vec![];
                if voice.is_some() {
                    let inside = in_room(&id);
                    summary.push(if inside > 0 {
                        zrzur_i18n::t_args(
                            "{inside} in the room now",
                            &[("inside", (inside as i64).into())],
                        )
                    } else {
                        t("Nobody in the room").into_owned()
                    });
                } else if let Some(d) = description.as_ref().filter(|d| !d.is_empty()) {
                    summary.push(d.lines().next().unwrap_or_default().to_owned());
                }
                if *nsfw {
                    summary.push(t("Age-restricted").into_owned());
                }
                let busy = self.saving.as_deref() == Some(id.as_str());
                let select = if voice.is_some() {
                    let current = voice.as_ref().and_then(|v| v.max_users).unwrap_or(0) as u64;
                    let options = with_current(&LIMITS, current)
                        .into_iter()
                        .map(|n| (n, limit(n)))
                        .collect();
                    let (w, cid) = (weak.clone(), id.clone());
                    choose(
                        &p,
                        SharedString::from(format!("room-size-{id}")),
                        None,
                        &current,
                        options,
                        200.,
                        move |n, _, cx| {
                            let _ = w.update(cx, |this, cx| {
                                this.edit(cid.clone(), json!({ "voice": { "max_users": n } }), cx)
                            });
                        },
                    )
                    .into_any_element()
                } else {
                    let current = slowmode.unwrap_or(0);
                    let options = with_current(&SLOWMODE, current)
                        .into_iter()
                        .map(|v| {
                            (
                                v,
                                if v == 0 {
                                    t("Slow mode off").into_owned()
                                } else {
                                    tf("Slow mode: {0}", &[arg(duration(v))])
                                },
                            )
                        })
                        .collect();
                    let (w, cid) = (weak.clone(), id.clone());
                    choose(
                        &p,
                        SharedString::from(format!("slowmode-{id}")),
                        None,
                        &current,
                        options,
                        200.,
                        move |v, _, cx| {
                            let _ = w.update(cx, |this, cx| {
                                this.edit(cid.clone(), json!({ "slowmode": v }), cx)
                            });
                        },
                    )
                    .into_any_element()
                };
                // the select is off (and occluded) while saving or without the permission
                let secondary =
                    div()
                        .relative()
                        .w(px(200.))
                        .child(select)
                        .when(busy || !editable, |d| {
                            d.opacity(if busy { 0.6 } else { 0.5 })
                                .child(div().absolute().top_0().left_0().size_full().occlude())
                        });
                let (st, cid) = (state.clone(), id.clone());
                let mut tools = hrow().gap(px(4.)).child(
                    tool(
                        &p,
                        SharedString::from(format!("channel-settings-{id}")),
                        L::Settings,
                        tf("Settings of {0}", &[arg(name.clone())]),
                        false,
                    )
                    .on_click(move |_, _, cx| channel::go(&st, &cid, "overview", cx)),
                );
                if editable {
                    let (st, cid) = (state.clone(), id.clone());
                    tools = tools.child(
                        tool(
                            &p,
                            SharedString::from(format!("channel-delete-{id}")),
                            L::Trash,
                            tf("Delete {0}", &[arg(name.clone())]),
                            true,
                        )
                        .on_click(move |_, window, cx| channel::delete(window, cx, &st, &cid)),
                    );
                }
                let icon = if voice.is_some() {
                    L::Volume2
                } else if *announcement {
                    L::Megaphone
                } else {
                    L::Hash
                };
                let mut r = row(
                    SharedString::from(format!("channels-row-{id}")),
                    name.clone(),
                )
                .icon(icon)
                .secondary(secondary)
                .control(tools);
                if !summary.is_empty() {
                    r = r.description(summary.join(" · "));
                }
                sec = sec.row(r);
            }
            col = col.child(sec.render(&p));
        }
        col.into_any_element()
    }
}

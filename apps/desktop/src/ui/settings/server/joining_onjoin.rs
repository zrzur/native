//! When someone joins, ported from the web's `OnJoinSettings.tsx` and
//! `onJoin.ts`: roles everyone gets and a welcome message
//! (`/servers/{id}/on_join`). The server applies both on every way of
//! joining and never to bots; roles need Manage Roles, the message Manage
//! Server, and nobody hands out a role at or above their own.

#[allow(unused_imports)]
use crate::ui::kit::select::{SelectItem, SelectMenu}; // (lane controls) the app's one select
use gpui::{
    AppContext, Context, Entity, FontWeight, InteractiveElement, IntoElement, ParentElement,
    Render, SharedString, StatefulInteractiveElement, Styled, Window, div, prelude::FluentBuilder,
    px,
};
use gpui_component::{Icon, input::InputState, v_flex};
use gpui_kit_assets::IconName as L;
use serde_json::{Value, json};
use zrzur_i18n::{t, t_args};

use super::super::layout::{self, bits, box_bg, field, have};
use super::text_channels;
use crate::state::AppState;
use crate::ui::settings::parts::{self, Variant, hrow, row, text};
use crate::ui::{api_call, colors};

const MAX_ROLES: usize = 5;
const MAX_WELCOME: usize = 1000;
const MEMBER: &str = "{member}";
const SERVER: &str = "{server}";

/// Permission bits that let a role change the server or act on other
/// members (the server's own list, `onJoin.ts` `POWERFUL_BITS`).
const POWERFUL_BITS: [u32; 20] = [
    0, 1, 2, 3, 4, 6, 7, 8, 9, 11, 13, 23, 24, 33, 34, 35, 37, 38, 40, 42,
];

fn powerful_mask() -> u64 {
    POWERFUL_BITS.iter().fold(0u64, |m, b| m | (1u64 << b))
}

/// `isPowerful(allow)`
pub(super) fn is_powerful(allow: i64) -> bool {
    (allow as u64) & powerful_mask() != 0
}

/// As the API stores it (`OnJoin`) and as the screen edits it (`OnJoinDraft`).
#[derive(Clone, Default, PartialEq)]
struct Draft {
    roles: Vec<String>,
    welcome_on: bool,
    channel: String,
    content: String,
}

impl Draft {
    /// `draftOf(stored)`
    fn of(v: &Value) -> Draft {
        let welcome = v.get("welcome").filter(|w| !w.is_null());
        Draft {
            roles: v
                .get("roles")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|r| r.as_str().map(str::to_owned))
                .collect(),
            welcome_on: welcome.is_some(),
            channel: welcome
                .and_then(|w| w.get("channel"))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            content: welcome
                .and_then(|w| w.get("content"))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
        }
    }

    /// `bodyOf(draft, confirmPowerful)`
    fn body(&self, confirm: bool) -> Value {
        let mut b = json!({ "roles": self.roles });
        if self.welcome_on {
            b["welcome"] = json!({ "channel": self.channel, "content": self.content.trim() });
        }
        if confirm {
            b["confirm_powerful_roles"] = json!(true);
        }
        b
    }

    /// `problemOf(draft)`
    fn problem(&self) -> Option<&'static str> {
        if !self.welcome_on {
            return None;
        }
        if self.channel.is_empty() {
            return Some("channel");
        }
        let n = self.content.trim().chars().count();
        if n == 0 {
            Some("empty")
        } else if n > MAX_WELCOME {
            Some("long")
        } else {
            None
        }
    }
}

/// `insertAt(text, token, start)`: a space where words would touch.
fn insert_at(text: &str, token: &str, at: usize) -> String {
    let at = at.min(text.len());
    let at = (0..=at)
        .rev()
        .find(|i| text.is_char_boundary(*i))
        .unwrap_or(0);
    let (before, after) = text.split_at(at);
    let lead = if !before.is_empty() && !before.ends_with(char::is_whitespace) {
        " "
    } else {
        ""
    };
    let tail = if !after.is_empty()
        && !after.starts_with(|c: char| c.is_whitespace() || ".,!?؟،".contains(c))
    {
        " "
    } else {
        ""
    };
    format!("{before}{lead}{token}{tail}{after}")
}

/// `deadChannelNames(content, names)`: `#name` typed as text.
fn dead_channel_names(content: &str, names: &[String]) -> Vec<String> {
    let known: Vec<String> = names.iter().map(|n| n.to_lowercase()).collect();
    let word = |c: char| c.is_alphanumeric() || c == '_' || c == '-';
    let chars: Vec<char> = content.chars().collect();
    let mut found: Vec<String> = vec![];
    for (i, c) in chars.iter().enumerate() {
        if *c != '#' {
            continue;
        }
        if i > 0 && (chars[i - 1] == '<' || word(chars[i - 1])) {
            continue;
        }
        let name: String = chars[i + 1..].iter().take_while(|c| word(**c)).collect();
        if !name.is_empty() && known.contains(&name.to_lowercase()) && !found.contains(&name) {
            found.push(name);
        }
    }
    found
}

pub struct OnJoinSettings {
    state: Entity<AppState>,
    server: String,
    stored: Option<Value>,
    load_error: Option<String>,
    /// The draft; `None` while nothing was changed (it shows what is stored).
    draft: Option<Draft>,
    content: Entity<InputState>,
    confirmed: bool,
    pending: bool,
    error: Option<String>,
}

impl OnJoinSettings {
    pub fn new(
        state: Entity<AppState>,
        server: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let placeholder = t_args(
            "Welcome {MEMBER} to {SERVER}!",
            &[("MEMBER", MEMBER.into()), ("SERVER", SERVER.into())],
        );
        let content = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        cx.observe(&content, |this: &mut Self, input, cx| {
            let v = input.read(cx).value().to_string();
            if this.now().content != v {
                this.change(cx, |d| d.content = v);
            }
            cx.notify();
        })
        .detach();
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        // debug: `onjoin-role <role id>`, `onjoin-welcome`, `onjoin-channel <id>`,
        // `onjoin-text <text>`, `onjoin-save`, `onjoin-discard`
        cx.subscribe_in(
            &state,
            window,
            |this, _, ev: &crate::state::StateEvent, window, cx| {
                if let crate::state::StateEvent::Dev(cmd) = ev {
                    let arg = cmd.arg.trim().to_owned();
                    match cmd.name.as_str() {
                        "onjoin-role" => this.toggle_role(arg, cx),
                        "onjoin-welcome" => this.change(cx, |d| d.welcome_on = !d.welcome_on),
                        "onjoin-channel" => this.change(cx, |d| d.channel = arg),
                        "onjoin-text" => this
                            .content
                            .update(cx, |i, cx| i.set_value(arg, window, cx)),
                        "onjoin-save" => this.save(cx),
                        "onjoin-discard" => this.discard(window, cx),
                        _ => {}
                    }
                }
            },
        )
        .detach();
        let mut this = Self {
            state,
            server,
            stored: None,
            load_error: None,
            draft: None,
            content,
            confirmed: false,
            pending: false,
            error: None,
        };
        this.fetch(window, cx);
        this
    }

    fn fetch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let server = self.server.clone();
        let handle = window.window_handle();
        api_call(
            &self.state,
            cx,
            move |api| async move { api.server_on_join(&server).await },
            move |this: &mut Self, r, cx| {
                match r {
                    Ok(v) => {
                        let content = Draft::of(&v).content;
                        this.stored = Some(v);
                        let input = this.content.clone();
                        let _ = handle.update(cx, |_, w, cx| {
                            input.update(cx, |i, cx| i.set_value(content, w, cx))
                        });
                        this.draft = None;
                    }
                    Err(e) => this.load_error = Some(e),
                }
                cx.notify();
            },
        );
    }

    fn stored_draft(&self) -> Draft {
        self.stored.as_ref().map(Draft::of).unwrap_or_default()
    }

    /// `now()`: the draft, or what is stored.
    fn now(&self) -> Draft {
        self.draft.clone().unwrap_or_else(|| self.stored_draft())
    }

    fn change(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut Draft)) {
        let mut d = self.now();
        f(&mut d);
        self.error = None;
        self.draft = Some(d);
        cx.notify();
    }

    fn dirty(&self) -> bool {
        self.now().body(false) != self.stored_draft().body(false)
    }

    /// Roles a person hands out (a bot's own role belongs to the bot), by rank.
    fn roles(&self, cx: &gpui::App) -> Vec<(String, String, Option<String>, i64)> {
        let s = self.state.read(cx);
        let Some(sv) = s.store.servers.get(&self.server) else {
            return vec![];
        };
        let mut all: Vec<_> = sv
            .roles
            .iter()
            .filter(|(_, r)| r.owner.is_none())
            .map(|(id, r)| (id.clone(), r.name.clone(), r.colour.clone(), r.rank))
            .collect();
        all.sort_by(|a, b| a.3.cmp(&b.3).then(a.0.cmp(&b.0)));
        all
    }

    fn allow_of(&self, role: &str, cx: &gpui::App) -> i64 {
        self.state
            .read(cx)
            .store
            .servers
            .get(&self.server)
            .and_then(|sv| sv.roles.get(role))
            .map(|r| r.permissions.a)
            .unwrap_or(0)
    }

    /// `toggleRole(list, id)`
    fn toggle_role(&mut self, id: String, cx: &mut Context<Self>) {
        if id.is_empty() {
            return;
        }
        self.confirmed = false;
        self.change(cx, |d| {
            if d.roles.contains(&id) {
                d.roles.retain(|r| r != &id);
            } else if d.roles.len() < MAX_ROLES {
                d.roles.push(id);
            }
        });
    }

    fn insert(&mut self, token: &str, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.content.read(cx).value().to_string();
        let at = self.content.read(cx).cursor();
        let value = insert_at(&now, token, at);
        self.content.update(cx, |i, cx| {
            i.set_value(value, window, cx);
            i.focus(window, cx);
        });
    }

    fn powerful(&self, cx: &gpui::App) -> Vec<String> {
        let now = self.now();
        self.roles(cx)
            .into_iter()
            .filter(|r| now.roles.contains(&r.0) && is_powerful(self.allow_of(&r.0, cx)))
            .map(|r| r.1)
            .collect()
    }

    fn blocked(&self, cx: &gpui::App) -> bool {
        !self.dirty()
            || self.pending
            || self.now().problem().is_some()
            || (!self.powerful(cx).is_empty() && !self.confirmed)
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        if self.blocked(cx) {
            return;
        }
        self.pending = true;
        self.error = None;
        cx.notify();
        let body = self.now().body(self.confirmed);
        let server = self.server.clone();
        api_call(
            &self.state,
            cx,
            move |api| async move { api.set_server_on_join(&server, &body).await },
            |this: &mut Self, r, cx| {
                this.pending = false;
                match r {
                    Ok(v) => {
                        this.stored = Some(v);
                        this.draft = None;
                        this.confirmed = false;
                    }
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }

    fn discard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.draft = None;
        self.confirmed = false;
        self.error = None;
        let content = self.stored_draft().content;
        self.content
            .update(cx, |i, cx| i.set_value(content, window, cx));
        cx.notify();
    }

    /// The message as a new member sees it (`previewOf`): you stand in for
    /// the member, channel links show as #name.
    fn preview(&self, content: &str, cx: &gpui::App) -> String {
        let s = self.state.read(cx);
        let me = s
            .store
            .me
            .as_ref()
            .and_then(|id| s.store.users.get(id))
            .map(|u| u.display_name.clone().unwrap_or_else(|| u.username.clone()));
        let server = s
            .store
            .servers
            .get(&self.server)
            .map(|v| v.name.clone())
            .unwrap_or_default();
        let mut out = content
            .split(MEMBER)
            .collect::<Vec<_>>()
            .join(&format!("@{}", me.unwrap_or_default()))
            .split(SERVER)
            .collect::<Vec<_>>()
            .join(&server);
        for (id, name) in text_channels(s, &self.server) {
            out = out.replace(&format!("<#{id}>"), &format!("#{name}"));
        }
        out
    }
}

/// `Chip`: 34 high, 12 inline padding, a pill with the subtle border; the
/// pressed one takes the accent rim and a 16% accent wash.
fn chip(
    p: &crate::theme::Palette,
    id: impl Into<SharedString>,
    pressed: bool,
    disabled: bool,
) -> gpui::Stateful<gpui::Div> {
    let hover = p.hover;
    hrow()
        .id(gpui::ElementId::Name(id.into()))
        .flex_none()
        .items_center()
        .gap(px(6.))
        .min_h(px(34.))
        .px(px(12.))
        .rounded(px(999.))
        .border_1()
        .border_color(if pressed {
            p.accent
        } else {
            parts::border_subtle()
        })
        .when(pressed, |d| d.bg(p.accent.opacity(0.16)))
        .text_size(px(14.))
        .text_color(if pressed {
            p.fg_primary
        } else {
            p.fg_secondary
        })
        .when(disabled, |d| d.opacity(0.6))
        .when(!disabled, |d| {
            d.cursor_pointer().hover(move |d| d.bg(hover))
        })
}

impl Render for OnJoinSettings {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        if let Some(e) = self.load_error.clone() {
            return v_flex().w_full().child(
                parts::untitled()
                    .row(row("onjoin-error", e).icon(L::CircleAlert))
                    .render(&p),
            );
        }
        let page = cx.entity();
        let s = self.state.read(cx);
        let can_roles = have(s, &self.server, bits::MANAGE_ROLE);
        let can_message = have(s, &self.server, bits::MANAGE_SERVER);
        let channels = text_channels(s, &self.server);
        let now = self.now();
        let pending = self.pending;
        let roles = self.roles(cx);
        let powerful = self.powerful(cx);

        // ------------------------------------------------ roles
        let mut inside = v_flex().w_full().p(px(16.)).gap(px(16.));
        if roles.is_empty() {
            inside = inside.child(parts::note(
                &p,
                t("This server has no roles yet. Make one in Roles first.").into_owned(),
            ));
        } else {
            let mut chips = hrow().w_full().flex_wrap().items_center().gap(px(8.));
            for (id, name, colour, _) in roles.iter().cloned() {
                let on = now.roles.contains(&id);
                let strong = is_powerful(self.allow_of(&id, cx));
                let dot = colour
                    .as_deref()
                    .and_then(crate::ui::chat::css_colour)
                    .unwrap_or(p.fg_muted);
                let pg = page.clone();
                let rid = id.clone();
                let disabled = !can_roles || pending;
                chips = chips.child(
                    chip(&p, format!("onjoin-role-{id}"), on, disabled)
                        .when(!disabled, |d| {
                            d.on_click(move |_, _, cx| {
                                pg.update(cx, |this, cx| this.toggle_role(rid.clone(), cx))
                            })
                        })
                        .child(div().flex_none().size(px(10.)).rounded_full().bg(dot))
                        .child(name)
                        .when(strong, |d| {
                            d.child(
                                Icon::new(L::TriangleAlert)
                                    .size(px(14.))
                                    .text_color(p.warning),
                            )
                        }),
                );
            }
            inside = inside.child(chips);
        }
        if !powerful.is_empty() {
            let pg = page.clone();
            let confirmed = self.confirmed;
            inside = inside.child(
                hrow()
                    .w_full()
                    .gap(px(12.))
                    .p(px(12.))
                    .rounded(px(10.))
                    .border_1()
                    .border_color(p.warning)
                    .child(Icon::new(L::TriangleAlert).size(px(20.)).text_color(p.warning).flex_none())
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(layout::start(text(t("Everyone who joins would be able to manage or moderate").into_owned(), 14., 20., FontWeight::SEMIBOLD, p.fg_primary)))
                            .child(layout::start(
                                text(
                                    t_args(
                                        "{0} can change the server or act on other members. A stranger with an invite link gets it too.",
                                        &[("0", powerful.join(", ").into())],
                                    ),
                                    13.,
                                    18.,
                                    FontWeight::NORMAL,
                                    p.fg_secondary,
                                )
                                .mt(px(4.)),
                            ))
                            .child(
                                hrow()
                                    .items_center()
                                    .gap(px(12.))
                                    .min_h(px(44.))
                                    .mt(px(8.))
                                    .child(parts::toggle(&p, "onjoin-powerful-yes", confirmed, move |on, _, cx| {
                                        pg.update(cx, |this, cx| {
                                            if !this.pending {
                                                this.confirmed = on;
                                                cx.notify();
                                            }
                                        })
                                    }))
                                    .child(text(t("Give it to everyone anyway").into_owned(), 14., 20., FontWeight::NORMAL, p.fg_primary)),
                            ),
                    ),
            );
        }
        if !can_roles {
            inside = inside.child(parts::note(
                &p,
                t("Choosing these roles needs the Manage Roles permission.").into_owned(),
            ));
        }
        let roles_section = parts::section(t("Roles for everyone who joins").into_owned())
            .description(t_args(
                "Bots get none. Up to {MAX_ROLES} roles.",
                &[("MAX_ROLES", MAX_ROLES.into())],
            ))
            .child(inside);

        // ------------------------------------------------ welcome message
        let pg = page.clone();
        let mut welcome = parts::section(t("Welcome message").into_owned()).description(t("Nobody is notified.").into_owned()).row(
            row("onjoin-welcome", t("Post a welcome message").into_owned())
                .icon(L::Hand)
                .description(if now.welcome_on {
                    t("On. When many people join at once, the first ten of each minute are welcomed.").into_owned()
                } else {
                    t("Off. Nothing is posted when someone joins.").into_owned()
                })
                .disabled(!can_message || pending)
                .when(can_message && !pending, |r| {
                    let pg = pg.clone();
                    r.on_click(move |_, cx| pg.update(cx, |this, cx| this.change(cx, |d| d.welcome_on = !d.welcome_on)))
                })
                .control(parts::toggle(&p, "onjoin-welcome-t", now.welcome_on, {
                    let pg = pg.clone();
                    move |on, _, cx| pg.update(cx, |this, cx| this.change(cx, |d| d.welcome_on = on))
                })),
        );
        if now.welcome_on {
            let shown = channels
                .iter()
                .find(|c| c.0 == now.channel)
                .map(|c| c.1.clone())
                .unwrap_or_else(|| t("Choose a channel").into_owned());
            let menu_channels = channels.clone();
            let pg = page.clone();
            let current = now.channel.clone();
            welcome = welcome.row(
                row("onjoin-channel", t("Channel").into_owned())
                    .icon(L::Hash)
                    .description(t("Where the message appears.").into_owned())
                    .control(parts::select(
                        &p,
                        "onjoin-channel-s",
                        shown,
                        260.,
                        move |mut menu, _, _| {
                            let pg0 = pg.clone();
                            menu = menu.item(
                                SelectItem::new(t("Choose a channel").into_owned())
                                    .checked(current.is_empty())
                                    .on_click(move |_, _, cx| {
                                        pg0.update(cx, |this, cx| {
                                            this.change(cx, |d| d.channel.clear())
                                        })
                                    }),
                            );
                            for (id, name) in menu_channels.clone() {
                                let pg = pg.clone();
                                let checked = id == current;
                                menu =
                                    menu.item(SelectItem::new(name).checked(checked).on_click(
                                        move |_, _, cx| {
                                            pg.update(cx, |this, cx| {
                                                this.change(cx, |d| d.channel = id.clone())
                                            })
                                        },
                                    ));
                            }
                            menu
                        },
                    )),
            );
            let p1 = page.clone();
            let p2 = page.clone();
            let p3 = page.clone();
            let link_channels = channels.clone();
            let names: Vec<String> = channels.iter().map(|c| c.1.clone()).collect();
            let dead = dead_channel_names(&now.content, &names);
            let trimmed = now.content.trim().to_owned();
            let mut box_ = v_flex()
                .w_full()
                .p(px(16.))
                .gap(px(16.))
                .child(field(
                    &p,
                    "onjoin-text",
                    None,
                    &self.content,
                    Some(MAX_WELCOME),
                    window,
                    cx,
                ))
                .child(
                    hrow()
                        .w_full()
                        .flex_wrap()
                        .items_center()
                        .gap(px(8.))
                        .child(
                            chip(&p, "onjoin-member", false, !can_message)
                                .when(can_message, |d| {
                                    d.on_click(move |_, w, cx| {
                                        p1.update(cx, |this, cx| this.insert(MEMBER, w, cx))
                                    })
                                })
                                .child(Icon::new(L::AtSign).size(px(14.)).text_color(p.warning))
                                .child(t("The member").into_owned()),
                        )
                        .child(
                            chip(&p, "onjoin-server", false, !can_message)
                                .when(can_message, |d| {
                                    d.on_click(move |_, w, cx| {
                                        p2.update(cx, |this, cx| this.insert(SERVER, w, cx))
                                    })
                                })
                                .child(Icon::new(L::House).size(px(14.)).text_color(p.warning))
                                .child(t("The server's name").into_owned()),
                        )
                        .child(parts::select(
                            &p,
                            "onjoin-link",
                            t("Add a channel link").into_owned(),
                            260.,
                            move |mut menu, _, _| {
                                for (id, name) in link_channels.clone() {
                                    let p3 = p3.clone();
                                    menu = menu.item(SelectItem::new(name).on_click(
                                        move |_, w, cx| {
                                            p3.update(cx, |this, cx| {
                                                this.insert(&format!("<#{id}>"), w, cx)
                                            })
                                        },
                                    ));
                                }
                                menu
                            },
                        )),
                );
            if let Some(name) = dead.first() {
                box_ = box_.child(layout::start(
                    text(
                        t_args("#{0} typed like this is plain text, not a link. Use \"Add a channel link\" so people can tap it.", &[("0", name.as_str().into())]),
                        13.,
                        18.,
                        FontWeight::NORMAL,
                        p.warning,
                    ),
                ));
            }
            if !trimmed.is_empty() {
                box_ = box_
                    .child(layout::start(text(
                        t("As a new member sees it").into_owned(),
                        12.,
                        16.,
                        FontWeight::BOLD,
                        p.fg_secondary,
                    )))
                    .child(
                        div()
                            .w_full()
                            .p(px(12.))
                            .rounded(px(crate::ui::kit::shape::card()))
                            .border_1()
                            .border_color(parts::card_border())
                            .bg(box_bg())
                            .text_size(px(14.))
                            .line_height(px(20.))
                            .text_color(p.fg_primary)
                            .child(self.preview(&trimmed, cx)),
                    );
            }
            if now.problem() == Some("channel") {
                box_ = box_.child(parts::note(
                    &p,
                    t("Choose a channel for the message.").into_owned(),
                ));
            }
            welcome = welcome.child(box_);
        }

        // ------------------------------------------------ actions
        let show_actions = self.dirty() || self.error.is_some();
        let blocked = self.blocked(cx);
        let actions = show_actions.then(|| {
            let pd = page.clone();
            let ps = page.clone();
            parts::untitled()
                .child(
                    v_flex()
                        .w_full()
                        .p(px(16.))
                        .gap(px(16.))
                        .when_some(self.error.clone(), |d, e| {
                            d.child(layout::error_text(&p, e))
                        })
                        .child(
                            hrow()
                                .w_full()
                                .map(crate::ui::kit::justify_row_end)
                                .gap(px(8.))
                                .child(
                                    parts::button(
                                        &p,
                                        "onjoin-discard",
                                        t("Discard").into_owned(),
                                        Variant::Tonal,
                                    )
                                    .when(pending, |d| d.opacity(0.5))
                                    .when(!pending, |d| {
                                        d.on_click(move |_, w, cx| {
                                            pd.update(cx, |this, cx| this.discard(w, cx))
                                        })
                                    }),
                                )
                                .child(
                                    parts::button(
                                        &p,
                                        "onjoin-save",
                                        t("Save").into_owned(),
                                        Variant::Filled,
                                    )
                                    .when(blocked, |d| d.opacity(0.5))
                                    .when(!blocked, |d| {
                                        d.on_click(move |_, _, cx| {
                                            ps.update(cx, |this, cx| this.save(cx))
                                        })
                                    }),
                                ),
                        ),
                )
                .render(&p)
        });

        v_flex()
            .w_full()
            .gap(px(32.))
            .child(roles_section.render(&p))
            .child(welcome.render(&p))
            .children(actions)
    }
}

//! (lane devportal) `settings/user/bots/OfficialServer.tsx` and
//! `officialLink.ts`: a verified bot's official server (its support
//! server). One of the owner's own servers, linked here, gets the custom
//! link zrzur.cc/<code> made from the bot's name, and the bot's profile a
//! "Support server" button that opens it.
//!
//! Routes: `PUT|DELETE /bots/:id/official_server`, `GET /bots/:id/invite`
//! (the link when the server isn't cached), `GET /servers/:id/members/:bot`
//! (whether the bot is in a server).

use std::collections::{HashMap, HashSet};

use gpui::{
    AnyElement, AppContext, ClipboardItem, Context, Entity, FontWeight, InteractiveElement,
    IntoElement, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Window,
    div, img, prelude::FluentBuilder, px,
};
use gpui_component::{
    input::{InputEvent, InputState},
    v_flex,
};
use gpui_kit_assets::IconName as L;
use serde_json::{Value, json};
use zrzur_i18n::t;

use super::{Part, call, describe, dim, form_panel, helper, label, muted, refused, rich};
use crate::state::AppState;
use crate::theme::Palette;
use crate::ui::settings::parts::{self, Variant, hrow, row, section};

/// `officialCode`: lowercase, every run of other characters one hyphen,
/// none at either end. Empty when nothing of the name is left.
pub fn official_code(name: &str) -> String {
    let lower = name.to_lowercase();
    let mut out = String::new();
    let mut gap = false;
    for c in lower.chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            if gap && !out.is_empty() {
                out.push('-');
            }
            gap = false;
            out.push(c);
        } else {
            gap = true;
        }
    }
    out
}

/// 3 to 32 of a-z, 0-9 and "-", no "-" at either end or twice in a row
fn name_ok(value: &str) -> bool {
    let n = value.len();
    (3..=32).contains(&n)
        && value.split('-').all(|part| {
            !part.is_empty()
                && part
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        })
}

/// zrzur.cc/<code>, as people see it
fn shown(code: &str) -> String {
    let link = crate::ui::modals::invite_link(code);
    link.trim_start_matches("https://")
        .trim_start_matches("http://")
        .to_owned()
}

/// `Membership`
#[derive(Clone, Copy, PartialEq)]
enum Membership {
    Member,
    Absent,
    Unknown,
}

#[derive(Clone, Copy, PartialEq)]
enum Busy {
    Link,
    Unlink,
}

/// One of the owner's servers.
#[derive(Clone)]
struct Owned {
    id: String,
    name: String,
    icon: Option<String>,
    flags: i64,
    vanity: Option<String>,
}

impl Owned {
    /// an official or partner server keeps the link it has (flags 1, 4)
    fn keeps_own(&self) -> bool {
        self.vanity.is_some() && (self.flags & 1 != 0 || self.flags & 4 != 0)
    }
}

pub struct OfficialServer {
    state: Entity<AppState>,
    bot_id: String,
    verified: bool,
    /// the record is still being read
    loading: bool,
    username: Option<String>,
    linked_id: Option<String>,
    code: Option<String>,
    picked: Option<String>,
    busy: Option<Busy>,
    armed: bool,
    copied: bool,
    error: Option<String>,
    membership: HashMap<String, Membership>,
    looked: HashSet<String>,
    /// the link name the owner typed; until then the bot's name is offered
    name: Option<String>,
    renaming: bool,
    name_input: Entity<InputState>,
    /// the field shows `chosen()` on the next frame
    sync_input: bool,
}

impl OfficialServer {
    pub fn new(
        state: Entity<AppState>,
        bot_id: String,
        verified: bool,
        username: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let name_input = cx.new(|cx| InputState::new(window, cx));
        cx.subscribe_in(
            &name_input,
            window,
            |this: &mut Self, input, ev: &InputEvent, _, cx| {
                if matches!(ev, InputEvent::Change) {
                    // `typeName`
                    let raw = input.read(cx).value().to_string();
                    let typed: String = raw
                        .trim()
                        .to_lowercase()
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join("-");
                    if typed != raw {
                        this.sync_input = true;
                    }
                    this.name = Some(typed);
                    cx.notify();
                }
            },
        )
        .detach();
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        Self {
            state,
            bot_id,
            verified,
            loading: true,
            username,
            linked_id: None,
            code: None,
            picked: None,
            busy: None,
            armed: false,
            copied: false,
            error: None,
            membership: HashMap::new(),
            looked: HashSet::new(),
            name: None,
            renaming: false,
            name_input,
            sync_input: true,
        }
    }

    /// The tab opened again: a bot added since then can be chosen.
    pub fn look_again(&mut self, cx: &mut Context<Self>) {
        self.looked.clear();
        self.membership
            .retain(|_, m| matches!(m, Membership::Member));
        cx.notify();
    }

    /// The bot record arrived (`linked`, `username`, `loading=false`).
    pub fn set_record(
        &mut self,
        linked: Option<String>,
        username: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.loading = false;
        if username.is_some() && self.username.is_none() {
            self.username = username;
            self.sync_input = true;
        }
        self.linked_id = linked;
        if self.linked_id.is_none() {
            self.code = None;
        }
        self.fetch_code(cx);
        cx.notify();
    }

    fn preview(&self) -> String {
        official_code(self.username.as_deref().unwrap_or(""))
    }

    fn chosen(&self) -> String {
        self.name.clone().unwrap_or_else(|| self.preview())
    }

    fn name_error(&self) -> Option<String> {
        let c = self.chosen();
        (!c.is_empty() && !name_ok(&c))
            .then(|| t("3 to 32 characters: a-z, 0-9 and \"-\" between them.").into_owned())
    }

    /// the servers the reader owns, by name
    fn owned(&self, cx: &gpui::App) -> Vec<Owned> {
        let s = self.state.read(cx);
        let Some(me) = s.store.me.clone() else {
            return vec![];
        };
        let mut list: Vec<Owned> = s
            .store
            .servers
            .values()
            .filter(|sv| sv.owner == me)
            .map(|sv| Owned {
                id: sv.id.clone(),
                name: sv.name.clone(),
                icon: sv
                    .icon
                    .as_ref()
                    .and_then(|f| crate::ui::avatar::file_url(s, f)),
                flags: sv.flags as i64,
                vanity: sv.vanity_invite.as_ref().map(|v| v.code.clone()),
            })
            .collect();
        list.sort_by_key(|a| a.name.to_lowercase());
        list
    }

    fn linked_server(&self, cx: &gpui::App) -> Option<Owned> {
        let id = self.linked_id.as_ref()?;
        let s = self.state.read(cx);
        let sv = s.store.servers.get(id)?;
        Some(Owned {
            id: sv.id.clone(),
            name: sv.name.clone(),
            icon: sv
                .icon
                .as_ref()
                .and_then(|f| crate::ui::avatar::file_url(s, f)),
            flags: sv.flags as i64,
            vanity: sv.vanity_invite.as_ref().map(|v| v.code.clone()),
        })
    }

    /// the link's code: the answer to linking, else the server's own link
    fn link_code(&self, cx: &gpui::App) -> Option<String> {
        self.code
            .clone()
            .or_else(|| self.linked_server(cx).and_then(|s| s.vanity))
    }

    /// the server's link isn't in the cache: the bot's public page names it
    fn fetch_code(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.linked_id.clone() else {
            return;
        };
        if self.link_code(cx).is_some() {
            return;
        }
        let bot = self.bot_id.clone();
        call(
            &self.state,
            cx,
            move |api| async move { api.discover_public_bot(&bot).await },
            move |this: &mut Self, r, cx| {
                if let Ok(v) = r
                    && let Some(code) = v.get("official_server_invite").and_then(Value::as_str)
                    && this.linked_id.as_deref() == Some(id.as_str())
                {
                    this.code = Some(code.to_owned());
                    cx.notify();
                }
            },
        );
    }

    /// whether the bot is in each owned server: the member cache, then one look
    fn look_membership(&mut self, owned: &[Owned], cx: &mut Context<Self>) {
        if !self.verified || self.linked_id.is_some() || self.loading {
            return;
        }
        for server in owned {
            if !self.looked.insert(server.id.clone()) {
                continue;
            }
            if self
                .state
                .read(cx)
                .store
                .members
                .contains_key(&(server.id.clone(), self.bot_id.clone()))
            {
                self.membership
                    .insert(server.id.clone(), Membership::Member);
                continue;
            }
            let sid = server.id.clone();
            let (sv, bot) = (server.id.clone(), self.bot_id.clone());
            call(
                &self.state,
                cx,
                move |api| async move { api.member_as::<Value>(&sv, &bot).await },
                move |this: &mut Self, r, cx| {
                    let m = match r {
                        Ok(_) => Membership::Member,
                        Err(e) if e.kind().as_deref() == Some("NotFound") => Membership::Absent,
                        Err(_) => Membership::Unknown,
                    };
                    this.membership.insert(sid, m);
                    cx.notify();
                },
            );
        }
    }

    /// words for a refusal that say more here than the general ones
    fn refusal(&self, e: &zrzur_core::ApiError) -> String {
        match e.kind().as_deref() {
            Some("VanityTaken") => zrzur_i18n::t_args(
                "zrzur.cc/{0} is already taken. Pick another name.",
                &[("0", crate::ui::arg(self.chosen()))],
            ),
            Some("VanityReserved") => {
                t("This name can't be used for a link. Pick another name.").into_owned()
            }
            _ => describe(e),
        }
    }

    fn link(&mut self, server: Option<String>, cx: &mut Context<Self>) {
        let Some(server) = server.or_else(|| self.picked.clone()) else {
            return;
        };
        let own = self
            .owned(cx)
            .iter()
            .find(|s| s.id == server)
            .is_some_and(Owned::keeps_own);
        if self.busy.is_some() || (!own && !name_ok(&self.chosen())) {
            return;
        }
        self.busy = Some(Busy::Link);
        self.error = None;
        cx.notify();
        let body = if own {
            json!({ "server": server })
        } else {
            json!({ "server": server, "code": self.chosen() })
        };
        let bot = self.bot_id.clone();
        call(
            &self.state,
            cx,
            move |api| async move { api.set_official_server(&bot, &body).await },
            move |this: &mut Self, r, cx| {
                this.busy = None;
                match r {
                    Ok(answer) => {
                        this.code = answer
                            .get("code")
                            .and_then(Value::as_str)
                            .filter(|c| !c.is_empty())
                            .map(str::to_owned);
                        this.linked_id = Some(server);
                        this.picked = None;
                        this.name = None;
                        this.renaming = false;
                        this.sync_input = true;
                    }
                    Err(e) => {
                        if e.kind().as_deref() == Some("BotNotInServer") {
                            this.membership.insert(server, Membership::Absent);
                        }
                        this.error = Some(this.refusal(&e));
                    }
                }
                cx.notify();
            },
        );
    }

    fn unlink(&mut self, cx: &mut Context<Self>) {
        if self.busy.is_some() {
            return;
        }
        if !self.armed {
            self.armed = true;
            cx.notify();
            return;
        }
        self.armed = false;
        self.busy = Some(Busy::Unlink);
        self.error = None;
        cx.notify();
        let bot = self.bot_id.clone();
        call(
            &self.state,
            cx,
            move |api| async move { api.remove_official_server(&bot).await },
            |this: &mut Self, r, cx| {
                this.busy = None;
                match r {
                    Ok(()) => {
                        this.linked_id = None;
                        this.code = None;
                    }
                    Err(e) => this.error = Some(this.refusal(&e)),
                }
                cx.notify();
            },
        );
    }

    fn copy(&mut self, cx: &mut Context<Self>) {
        let Some(code) = self.link_code(cx) else {
            return;
        };
        cx.write_to_clipboard(ClipboardItem::new_string(crate::ui::modals::invite_link(
            &code,
        )));
        self.copied = true;
        cx.notify();
        cx.spawn(
            async move |this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(1500))
                    .await;
                let _ = this.update(cx, |v, cx| {
                    v.copied = false;
                    cx.notify();
                });
            },
        )
        .detach();
    }

    /// The link name field (`TextField` with the preview as helper).
    fn name_field(&self, title: String, p: &Palette) -> gpui::Div {
        let error = self.name_error();
        let chosen = self.chosen();
        v_flex()
            .gap(px(6.))
            .child(label(title, p))
            // the name is read left to right
            .child(div().child(crate::ui::kit::TextField::new(
                "official-name",
                &self.name_input,
            )))
            .child(match error {
                Some(e) => helper(e, true, p),
                None => helper(
                    shown(if chosen.is_empty() { "…" } else { &chosen }),
                    false,
                    p,
                ),
            })
    }
}

/// `Avatar size=32 shape="rounded-square"`
fn server_avatar(server: Option<&Owned>, p: &Palette) -> AnyElement {
    match server.and_then(|s| s.icon.clone()) {
        Some(u) => img(SharedString::from(u))
            .size(px(32.))
            .flex_none()
            .rounded(px(8.))
            .into_any_element(),
        None => div()
            .size(px(32.))
            .flex_none()
            .rounded(px(8.))
            .bg(p.field)
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(13.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(p.fg_primary)
            .child(crate::ui::dir_text::auto_line(crate::ui::avatar::initials(
                server.map(|s| s.name.as_str()).unwrap_or("?"),
            )))
            .into_any_element(),
    }
}

impl Render for OfficialServer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = crate::ui::colors(cx);
        if self.sync_input {
            self.sync_input = false;
            let v = self.chosen();
            if self.name_input.read(cx).value().to_string() != v {
                self.name_input
                    .update(cx, |s, cx| s.set_value(v, window, cx));
            }
        }
        let owned = self.owned(cx);
        self.look_membership(&owned, cx);
        let preview = self.preview();
        let mut sec = section(t("Official server").into_owned());
        let mut body: Vec<AnyElement> = vec![];
        if self.verified && self.linked_id.is_none() && !self.loading {
            let explain = if preview.is_empty() {
                muted(t("Pick your official server and the name of its link. The bot's profile shows a Support server button that opens it.").into_owned(), &p)
                    .text_size(px(13.))
                    .line_height(px(20.))
                    .text_color(p.fg_secondary)
            } else {
                rich(
                    "official-explain",
                    &zrzur_i18n::t_args(
                        "Pick your official server and the name of its link, for example <0>{0}</0>. The bot's profile shows a Support server button that opens it.",
                        &[("0", crate::ui::arg(shown(&preview)))],
                    ),
                    13.,
                    20.,
                    p.fg_secondary,
                    &p,
                    vec![Part::Code],
                )
            };
            sec = sec.bare();
            body.push(explain.mx(px(2.)).into_any_element());
        } else {
            sec = sec.bare();
        }
        if !self.verified {
            body.push(
                form_panel(&p)
                    .child(muted(
                        t("An official server and its custom link come with verification.")
                            .into_owned(),
                        &p,
                    ))
                    .into_any_element(),
            );
        } else if self.loading {
            body.push(
                form_panel(&p)
                    .child(muted(t("Loading…").into_owned(), &p))
                    .into_any_element(),
            );
        } else if self.linked_id.is_some() {
            let linked = self.linked_server(cx);
            let code = self.link_code(cx);
            let busy = self.busy.is_some();
            let mut actions = hrow().flex_wrap().items_center().gap(px(8.));
            if !linked.as_ref().is_some_and(Owned::keeps_own) {
                let this = cx.entity().downgrade();
                let code2 = code.clone();
                actions = actions.child(
                    dim(
                        parts::button(
                            &p,
                            "official-rename",
                            t("Change name").into_owned(),
                            Variant::Text,
                        ),
                        busy,
                    )
                    .on_click(move |_, _, cx| {
                        let _ = this.update(cx, |v, cx| {
                            if v.busy.is_some() {
                                return;
                            }
                            v.name = code2.clone();
                            v.renaming = !v.renaming;
                            v.sync_input = true;
                            cx.notify();
                        });
                    }),
                );
            }
            if code.is_some() {
                let this = cx.entity().downgrade();
                actions = actions.child(
                    parts::icon_button(
                        &p,
                        "official-copy",
                        L::Copy,
                        if self.copied {
                            t("Copied")
                        } else {
                            t("Copy link")
                        }
                        .into_owned(),
                        Variant::Tonal,
                    )
                    .on_click(move |_, _, cx| {
                        let _ = this.update(cx, |v, cx| v.copy(cx));
                    }),
                );
            }
            let this = cx.entity().downgrade();
            let unlink_label = match (self.busy, self.armed) {
                (Some(Busy::Unlink), _) => t("Unlinking…"),
                (_, true) => t("Press again to unlink"),
                _ => t("Unlink"),
            };
            actions = actions.child(
                dim(
                    parts::button(
                        &p,
                        "official-unlink",
                        unlink_label.into_owned(),
                        if self.armed {
                            Variant::Danger
                        } else {
                            Variant::Text
                        },
                    ),
                    busy,
                )
                .on_click(move |_, _, cx| {
                    let _ = this.update(cx, |v, cx| v.unlink(cx));
                }),
            );
            let linked_row = row(
                "official-linked",
                linked
                    .as_ref()
                    .map(|s| s.name.clone())
                    .unwrap_or_else(|| t("Your server").into_owned()),
            )
            .icon_el(server_avatar(linked.as_ref(), &p))
            .description_el(match &code {
                Some(c) => div()
                    .font_family(crate::ui::reading::code_font())
                    .text_color(p.fg_primary)
                    .child(shown(c)),
                None => div(),
            })
            .control(actions);
            body.push(parts::panel(&p).child(linked_row).into_any_element());
            if self.renaming {
                let chosen = self.chosen();
                let disabled = !name_ok(&chosen) || Some(&chosen) == code.as_ref() || busy;
                let t_save = cx.entity().downgrade();
                let t_cancel = cx.entity().downgrade();
                let linked_id = self.linked_id.clone();
                body.push(
                    form_panel(&p)
                        .child(self.name_field(t("New link name").into_owned(), &p))
                        .child(
                            hrow()
                                .flex_wrap()
                                .items_center()
                                .gap(px(8.))
                                .child(
                                    dim(
                                        parts::button(
                                            &p,
                                            "official-save-name",
                                            if self.busy == Some(Busy::Link) {
                                                t("Saving…")
                                            } else {
                                                t("Save name")
                                            }
                                            .into_owned(),
                                            Variant::Filled,
                                        ),
                                        disabled,
                                    )
                                    .on_click(
                                        move |_, _, cx| {
                                            if !disabled {
                                                let _ = t_save.update(cx, |v, cx| {
                                                    v.link(linked_id.clone(), cx)
                                                });
                                            }
                                        },
                                    ),
                                )
                                .child(
                                    parts::button(
                                        &p,
                                        "official-cancel-name",
                                        t("Cancel").into_owned(),
                                        Variant::Text,
                                    )
                                    .on_click(
                                        move |_, _, cx| {
                                            let _ = t_cancel.update(cx, |v, cx| {
                                                v.renaming = false;
                                                v.name = None;
                                                v.sync_input = true;
                                                cx.notify();
                                            });
                                        },
                                    ),
                                ),
                        )
                        .into_any_element(),
                );
            }
        } else if owned.is_empty() {
            body.push(
                form_panel(&p)
                    .child(muted(
                        t("You don't own a server yet. Create one and add the bot to it first.")
                            .into_owned(),
                        &p,
                    ))
                    .into_any_element(),
            );
        } else {
            let busy = self.busy.is_some();
            let mut choices = v_flex().gap(px(8.)).mb(px(12.));
            for server in &owned {
                let checked = self.picked.as_deref() == Some(server.id.as_str());
                let absent = self.membership.get(&server.id) == Some(&Membership::Absent);
                let this = cx.entity().downgrade();
                let sid = server.id.clone();
                let (card, hover, selected, strong) = (
                    p.card,
                    p.card_hover,
                    p.selected,
                    crate::ui::home_kit::tok::border_strong(),
                );
                choices = choices.child(
                    hrow()
                        .id(SharedString::from(format!("official-choice-{}", server.id)))
                        .items_center()
                        .gap(px(12.))
                        .min_h(px(44.))
                        .py(px(10.))
                        .px(px(14.))
                        .rounded(px(14.))
                        .border_1()
                        .border_color(if checked {
                            strong
                        } else {
                            parts::card_border()
                        })
                        .bg(if checked { selected } else { card })
                        .when(absent, |d| d.opacity(0.6))
                        .when(!absent, |d| {
                            d.cursor_pointer()
                                .when(!checked, |d| d.hover(move |d| d.bg(hover)))
                                .on_click(move |_, _, cx| {
                                    let _ = this.update(cx, |v, cx| {
                                        if v.busy.is_none() {
                                            v.picked = Some(sid.clone());
                                            cx.notify();
                                        }
                                    });
                                })
                        })
                        .child(
                            // the radio: 20px, accent when picked
                            div()
                                .flex_none()
                                .size(px(20.))
                                .rounded_full()
                                .border_2()
                                .border_color(if checked { p.accent } else { p.fg_muted })
                                .flex()
                                .items_center()
                                .justify_center()
                                .when(checked, |d| {
                                    d.child(div().size(px(10.)).rounded_full().bg(p.accent))
                                }),
                        )
                        .child(server_avatar(Some(server), &p))
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .gap(px(2.))
                                .child(
                                    crate::ui::home_kit::auto_dir(&server.name)
                                        .text_size(px(14.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(p.fg_primary)
                                        .truncate(),
                                )
                                .when(absent, |d| {
                                    d.child(helper(
                                        t("Add the bot to this server first").into_owned(),
                                        false,
                                        &p,
                                    ))
                                }),
                        ),
                );
            }
            let picked = owned
                .iter()
                .find(|s| Some(&s.id) == self.picked.as_ref())
                .cloned();
            let mut panel = form_panel(&p).gap(px(0.)).child(choices);
            match picked.as_ref().filter(|s| s.keeps_own()) {
                Some(s) => {
                    panel = panel.child(rich(
                        "official-keeps",
                        &zrzur_i18n::t_args(
                            "This server keeps its own link <0>{0}</0>, and the bot's Support server button opens it.",
                            &[("0", crate::ui::arg(shown(s.vanity.as_deref().unwrap_or(""))))],
                        ),
                        12.,
                        16.,
                        p.fg_muted,
                        &p,
                        vec![Part::Code],
                    ));
                }
                None => panel = panel.child(self.name_field(t("Link name").into_owned(), &p)),
            }
            // the link the picked server already has, which linking replaces
            if let Some(old) = picked
                .as_ref()
                .filter(|s| !s.keeps_own())
                .and_then(|s| s.vanity.clone())
            {
                panel = panel.child(
                    rich(
                        "official-replaces",
                        &zrzur_i18n::t_args(
                            "This server's current link <0>{0}</0> will be replaced by the bot's link.",
                            &[("0", crate::ui::arg(shown(&old)))],
                        ),
                        12.,
                        16.,
                        p.fg_muted,
                        &p,
                        vec![Part::Code],
                    )
                    .mt(px(8.)),
                );
            }
            let disabled = picked.is_none()
                || (!picked.as_ref().is_some_and(Owned::keeps_own) && !name_ok(&self.chosen()))
                || busy;
            let this = cx.entity().downgrade();
            panel = panel.child(
                hrow().mt(px(12.)).child(
                    dim(
                        parts::button(
                            &p,
                            "official-link",
                            if self.busy == Some(Busy::Link) {
                                t("Linking…")
                            } else {
                                t("Link server")
                            }
                            .into_owned(),
                            Variant::Filled,
                        ),
                        disabled,
                    )
                    .on_click(move |_, _, cx| {
                        if !disabled {
                            let _ = this.update(cx, |v, cx| v.link(None, cx));
                        }
                    }),
                ),
            );
            body.push(panel.into_any_element());
        }
        if let Some(e) = self.error.clone() {
            body.push(form_panel(&p).child(refused(e, &p)).into_any_element());
        }
        for b in body {
            sec = sec.child(b);
        }
        sec.render(&p)
    }
}

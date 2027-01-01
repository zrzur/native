//! Invites, ported from the web's `pages.tsx` `InvitesPage`,
//! `invites/VanityInvite.tsx` (with `vanityState.ts`) and
//! `invites/ListServerInvites.tsx`.
//!
//! Not ported: the Wings way to a custom link (the web's billing plans,
//! which the native app does not load), and the streamer-mode mask on codes.

#[allow(unused_imports)]
use crate::ui::kit::select::{SelectItem, SelectMenu}; // (lane controls) the app's one select
use std::collections::{HashMap, HashSet};
use std::time::Duration;

use gpui::{
    AnyElement, AppContext, Context, Entity, FontWeight, Hsla, InteractiveElement, IntoElement,
    ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Task, Window, div,
    prelude::FluentBuilder, px,
};
use gpui_component::{
    Icon,
    input::{Input, InputEvent, InputState},
    v_flex,
};
use gpui_kit_assets::IconName as L;
use zrzur_core::models as v0;
use zrzur_i18n::{t, t_args};

use super::layout::{self, Need, anchor, bits, have, missing, page_stack};
use super::members::{date, unix};
use crate::state::AppState;
use crate::theme::Palette;
use crate::ui::avatar::{avatar, file_url, user_avatar};
use crate::ui::settings::parts::{self, Variant, hrow, row, section, text};
use crate::ui::{api_call, arg, colors, is_rtl, tf};

const DAY: i64 = 24 * 60 * 60;
/// `vanityState.ts`
const VANITY_GRACE_DAYS: i64 = 7;
const VANITY_RESERVE_DAYS: i64 = 90;
const VANITY_NOTICE_DAYS: i64 = 30;

/// `VanityState`
#[derive(Clone, Copy, PartialEq)]
enum VanityState {
    Active,
    Grace { ends: i64 },
    Paused { released_at: i64 },
    Release,
}

/// `vanityState(belowLevelSince, now, via)`
fn vanity_state(below_level_since: Option<i64>, now: i64, wings: bool) -> VanityState {
    let Some(since) = below_level_since else {
        return VanityState::Active;
    };
    let grace = if wings {
        VANITY_GRACE_DAYS
    } else {
        VANITY_NOTICE_DAYS
    };
    let reserve = if wings {
        VANITY_RESERVE_DAYS
    } else {
        VANITY_NOTICE_DAYS
    };
    let ends = since + grace * DAY;
    if now < ends {
        return VanityState::Grace { ends };
    }
    let released_at = since + reserve * DAY;
    if now < released_at {
        return VanityState::Paused { released_at };
    }
    VanityState::Release
}

/// `VanityEligibility` (`GET /servers/{id}/vanity/eligibility`).
#[derive(Clone, Default, serde::Deserialize)]
struct Eligibility {
    eligible: bool,
    #[serde(default)]
    members: u64,
    #[serde(default)]
    min_members: u64,
    #[serde(default)]
    messages: u64,
    #[serde(default)]
    min_messages: u64,
    #[serde(default)]
    authors: u64,
    #[serde(default)]
    min_authors: u64,
    #[serde(default)]
    days: u64,
    #[serde(default)]
    link_ends_at: Option<String>,
}

/// The server's custom link as this page knows it.
#[derive(Clone, PartialEq)]
struct Vanity {
    code: String,
    channel: String,
    below_level_since: Option<i64>,
    wings: bool,
}

impl Vanity {
    fn from_api(v: &v0::ServerVanityInvite) -> Self {
        Self {
            code: v.code.clone(),
            channel: v.channel.clone(),
            below_level_since: v.below_level_since.as_ref().map(unix),
            wings: matches!(v.via, Some(v0::VanityPath::Wings)),
        }
    }
}

/// `isInviteCode`: letters, numbers and single hyphens, at most 32.
fn is_invite_code(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 32
        && value
            .split('-')
            .all(|part| !part.is_empty() && part.chars().all(|c| c.is_ascii_alphanumeric()))
}

/// `Intl.NumberFormat(locale)` for counts.
fn number(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Load {
    Loading,
    Failed,
    Ready,
}

/// One row of the invite list (`ServerInvite`).
#[derive(Clone)]
struct Invite {
    code: String,
    creator: String,
    channel: String,
    max_uses: Option<u64>,
    uses: u64,
    expires: Option<i64>,
}

pub struct InvitesPage {
    state: Entity<AppState>,
    server: String,

    // ---- custom link
    eligibility: Option<Eligibility>,
    /// The API has no rule (an older backend).
    no_rule: bool,
    /// What the last claim or removal answered, until the store has it.
    vanity: Option<Option<Vanity>>,
    code: Entity<InputState>,
    channel: String,
    pending: bool,
    error: Option<String>,
    armed: bool,
    copied: bool,
    copied_timer: Option<Task<()>>,
    /// Empty the field on the next draw (after a removal).
    clear_code: bool,

    // ---- invites
    invites: Vec<Invite>,
    invites_state: Load,
    /// Invite creators the store does not know.
    creators: HashMap<String, v0::User>,

    _subs: Vec<gpui::Subscription>,
}

impl InvitesPage {
    pub fn new(
        state: Entity<AppState>,
        server: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let current = state
            .read(cx)
            .store
            .servers
            .get(&server)
            .and_then(|s| s.vanity_invite.as_ref())
            .map(Vanity::from_api);
        let code = cx.new(|cx| {
            let mut i = InputState::new(window, cx);
            i.set_value(
                current.as_ref().map(|v| v.code.clone()).unwrap_or_default(),
                window,
                cx,
            );
            i
        });
        let subs = vec![
            cx.subscribe_in(
                &code,
                window,
                |this: &mut Self, _, ev: &InputEvent, _, cx| match ev {
                    InputEvent::Change => {
                        this.error = None;
                        cx.notify();
                    }
                    InputEvent::PressEnter { .. } => this.save(cx),
                    _ => {}
                },
            ),
            cx.observe(&state, |this: &mut Self, _, cx| {
                // the store caught up with the last claim or removal
                let store = this.store_vanity(cx);
                if this.vanity.as_ref().is_some_and(|v| *v == store) {
                    this.vanity = None;
                }
                cx.notify();
            }),
            // debug: `vanity-code <name>`, `vanity-channel <id|->`,
            // `vanity-save`, `vanity-remove`, `vanity-copy`,
            // `invite-delete <code>`, `invite-copy <code>`, `invite-create`
            cx.subscribe_in(
                &state,
                window,
                |this: &mut Self, _, ev: &crate::state::StateEvent, window, cx| {
                    if let crate::state::StateEvent::Dev(cmd) = ev {
                        this.dev(&cmd.name, &cmd.arg, window, cx)
                    }
                },
            ),
        ];
        let mut page = Self {
            state,
            server,
            eligibility: None,
            no_rule: false,
            vanity: None,
            code,
            channel: current.map(|v| v.channel).unwrap_or_default(),
            pending: false,
            error: None,
            armed: false,
            copied: false,
            copied_timer: None,
            clear_code: false,
            invites: vec![],
            invites_state: Load::Loading,
            creators: HashMap::new(),
            _subs: subs,
        };
        page.load_eligibility(cx);
        if have(page.state.read(cx), &page.server, bits::MANAGE_SERVER) {
            page.load_invites(cx);
        }
        page
    }

    fn dev(&mut self, name: &str, arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        match name {
            "vanity-code" => self
                .code
                .update(cx, |i, cx| i.set_value(arg.to_owned(), window, cx)),
            "vanity-channel" => {
                self.channel = if arg == "-" {
                    String::new()
                } else {
                    arg.to_owned()
                };
                cx.notify();
            }
            "vanity-save" => self.save(cx),
            "vanity-remove" => self.remove(cx),
            "vanity-copy" => self.copy(cx),
            "invite-delete" => self.ask_delete(arg.to_owned(), window, cx),
            "invite-copy" => crate::ui::modals::copy(cx, crate::ui::modals::invite_link(arg)),
            "invite-create" => self.create_invite(window, cx),
            _ => {}
        }
    }

    // ------------------------------------------------------------- custom link

    fn store_vanity(&self, cx: &gpui::App) -> Option<Vanity> {
        self.state
            .read(cx)
            .store
            .servers
            .get(&self.server)
            .and_then(|s| s.vanity_invite.as_ref())
            .map(Vanity::from_api)
    }

    /// `props.server.vanityInvite`
    fn current(&self, cx: &gpui::App) -> Option<Vanity> {
        match &self.vanity {
            Some(v) => v.clone(),
            None => self.store_vanity(cx),
        }
    }

    fn load_eligibility(&mut self, cx: &mut Context<Self>) {
        let server = self.server.clone();
        api_call(
            &self.state,
            cx,
            move |api| async move { api.vanity_eligibility_as::<Eligibility>(&server).await },
            |this: &mut Self, r, cx| {
                match r {
                    Ok(e) => {
                        this.eligibility = Some(e);
                        this.no_rule = false;
                    }
                    Err(_) => this.no_rule = true,
                }
                cx.notify();
            },
        );
    }

    fn unlocked(&self) -> bool {
        // without the rule the Wings level decides, which is not loaded here
        !self.no_rule && self.eligibility.as_ref().is_some_and(|e| e.eligible)
    }

    fn name(&self, cx: &gpui::App) -> String {
        self.code.read(cx).value().trim().to_lowercase()
    }

    fn name_problem(&self, cx: &gpui::App) -> Option<String> {
        let name = self.name(cx);
        if name.is_empty() {
            return None;
        }
        (name.len() < 3 || !is_invite_code(&name))
            .then(|| t("Use 3–32 letters, numbers or single hyphens.").into_owned())
    }

    fn can_save(&self, cx: &gpui::App) -> bool {
        let name = self.name(cx);
        let current = self.current(cx);
        let changed = name != current.as_ref().map(|v| v.code.as_str()).unwrap_or("")
            || self.channel != current.as_ref().map(|v| v.channel.as_str()).unwrap_or("");
        self.unlocked()
            && !name.is_empty()
            && self.name_problem(cx).is_none()
            && changed
            && !self.pending
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        if !self.can_save(cx) {
            return;
        }
        self.pending = true;
        self.error = None;
        cx.notify();
        let server = self.server.clone();
        let mut body = serde_json::json!({ "code": self.name(cx) });
        if !self.channel.is_empty() {
            body["channel"] = serde_json::Value::String(self.channel.clone());
        }
        api_call(
            &self.state,
            cx,
            move |api| async move { api.set_vanity(&server, &body).await },
            |this: &mut Self, r, cx| {
                this.pending = false;
                match r {
                    Ok(v) => {
                        let v = Vanity::from_api(&v);
                        this.channel = v.channel.clone();
                        this.vanity = Some(Some(v));
                    }
                    // the server says what is missing: the panel shows it
                    // once the numbers are read again
                    Err(e) => this.error = Some(e),
                }
                this.load_eligibility(cx);
                cx.notify();
            },
        );
    }

    /// "Remove", then "Press again to remove".
    fn remove(&mut self, cx: &mut Context<Self>) {
        if !self.armed {
            self.armed = true;
            cx.notify();
            return;
        }
        self.armed = false;
        self.pending = true;
        self.error = None;
        cx.notify();
        let server = self.server.clone();
        api_call(
            &self.state,
            cx,
            move |api| async move { api.remove_vanity(&server).await },
            |this: &mut Self, r, cx| {
                this.pending = false;
                match r {
                    Ok(()) => {
                        this.vanity = Some(None);
                        this.channel.clear();
                        this.clear_code = true;
                        this.load_eligibility(cx);
                    }
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }

    fn copy(&mut self, cx: &mut Context<Self>) {
        let Some(v) = self.current(cx) else { return };
        crate::ui::modals::copy(cx, crate::ui::modals::invite_link(&v.code));
        self.copied = true;
        self.copied_timer = Some(cx.spawn(
            async move |this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
                cx.background_executor()
                    .timer(Duration::from_millis(1500))
                    .await;
                let _ = this.update(cx, |this, cx| {
                    this.copied = false;
                    cx.notify();
                });
            },
        ));
        cx.notify();
    }

    // ------------------------------------------------------------- invites

    fn load_invites(&mut self, cx: &mut Context<Self>) {
        let server = self.server.clone();
        api_call(
            &self.state,
            cx,
            move |api| async move { api.server_invites(&server).await },
            |this: &mut Self, r, cx| {
                match r {
                    Ok(list) => {
                        this.invites = list
                            .into_iter()
                            .filter_map(|i| match i {
                                v0::Invite::Server {
                                    code,
                                    creator,
                                    channel,
                                    max_uses,
                                    uses,
                                    expires,
                                    ..
                                } => Some(Invite {
                                    code,
                                    creator,
                                    channel,
                                    max_uses,
                                    uses,
                                    expires: expires.as_ref().map(unix),
                                }),
                                _ => None,
                            })
                            .collect();
                        this.invites_state = Load::Ready;
                        this.load_creators(cx);
                    }
                    Err(e) => {
                        log::warn!("invites: {e}");
                        this.invites_state = Load::Failed;
                    }
                }
                cx.notify();
            },
        );
    }

    /// The creators the store does not have yet (`invite.creator`).
    fn load_creators(&mut self, cx: &mut Context<Self>) {
        let s = self.state.read(cx);
        let wanted: HashSet<String> = self
            .invites
            .iter()
            .map(|i| i.creator.clone())
            .filter(|id| s.store.user(id).is_none() && !self.creators.contains_key(id))
            .collect();
        for id in wanted {
            let user = id.clone();
            api_call(
                &self.state,
                cx,
                move |api| async move { api.user(&user).await },
                |this: &mut Self, r, cx| {
                    if let Ok(u) = r {
                        this.creators.insert(u.id.clone(), u);
                        cx.notify();
                    }
                },
            );
        }
    }

    /// `server.defaultChannel || server.channels[0]`
    fn default_channel(&self, cx: &gpui::App) -> Option<String> {
        let s = self.state.read(cx);
        let sv = s.store.servers.get(&self.server)?;
        let known = || {
            sv.channels
                .iter()
                .filter(|c| s.store.channels.contains_key(*c))
        };
        known()
            .find(|c| {
                zrzur_core::permissions::Perms::new(&s.store).channel(c) & bits::VIEW_CHANNEL != 0
            })
            .or_else(|| known().next())
            .cloned()
    }

    fn create_invite(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(channel) = self.default_channel(cx) else {
            return;
        };
        let dialog = crate::ui::modals::create_invite(window, cx, &self.state, &channel);
        // a new invite shows up as soon as the window closes
        cx.observe_release(&dialog, |this: &mut Self, _, cx| this.load_invites(cx))
            .detach();
    }

    fn ask_delete(&mut self, code: String, window: &mut Window, cx: &mut Context<Self>) {
        let page = cx.entity().downgrade();
        let state = self.state.clone();
        layout::confirm(
            window,
            cx,
            t("Delete this invite?").into_owned(),
            t("The link stops working at once for everyone who has it.").into_owned(),
            t("Delete invite").into_owned(),
            true,
            move |dialog, window, cx| {
                let (code, page) = (code.clone(), page.clone());
                let gone = code.clone();
                layout::confirm_call(
                    &state,
                    dialog,
                    window,
                    cx,
                    move |api| async move { api.delete_invite(&code).await },
                    move |cx| {
                        let _ = page.update(cx, |this, cx| {
                            this.invites.retain(|i| i.code != gone);
                            cx.notify();
                        });
                    },
                );
            },
        );
    }

    // ------------------------------------------------------------- render

    fn render_vanity(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let p = colors(cx);
        let current = self.current(cx);
        // an API without the rule: the Wings way, which needs billing
        if self.no_rule && current.is_none() {
            return None;
        }
        let now = chrono::Utc::now().timestamp();
        let state = vanity_state(
            current.as_ref().and_then(|v| v.below_level_since),
            now,
            current.as_ref().is_some_and(|v| v.wings),
        );
        let e = self.eligibility.clone();
        let min_members = number(e.as_ref().map(|e| e.min_members).unwrap_or(1000));
        let min_messages = number(e.as_ref().map(|e| e.min_messages).unwrap_or(100));
        let min_authors = number(e.as_ref().map(|e| e.min_authors).unwrap_or(20));
        let days = number(e.as_ref().map(|e| e.days).unwrap_or(30));
        let members_ok = e.as_ref().is_some_and(|e| e.members >= e.min_members);
        let activity_ok = e
            .as_ref()
            .is_some_and(|e| e.messages >= e.min_messages && e.authors >= e.min_authors);
        let ends_at = e
            .as_ref()
            .and_then(|e| e.link_ends_at.as_deref())
            .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
            .map(|d| d.timestamp())
            .or(match state {
                VanityState::Grace { ends } => Some(ends),
                _ => None,
            });
        let unlocked = self.unlocked();
        let loading = !self.no_rule && e.is_none();

        let success = layout::success();
        let aside = current.as_ref().and_then(|_| match state {
            VanityState::Grace { .. } => {
                Some(parts::status(&p, t("Ending soon"), Some(p.warning)).into_any_element())
            }
            VanityState::Paused { .. } => {
                Some(parts::status(&p, t("Paused"), Some(p.warning)).into_any_element())
            }
            VanityState::Active => {
                Some(parts::status(&p, t("Active"), Some(success)).into_any_element())
            }
            VanityState::Release => None,
        });
        let mut sec = section(t("Custom invite link")).description(tf(
            "Official and partner servers can have one, and so can servers with {0} members that are active ({1} messages from {2} members in {3} days).",
            &[arg(min_members.clone()), arg(min_messages.clone()), arg(min_authors.clone()), arg(days.clone())],
        ));
        if let Some(a) = aside {
            sec = sec.aside(a);
        }

        if loading && current.is_none() {
            sec = sec.row(row("vanity-checking", t("Checking this server…")).icon(L::Hourglass));
        } else if !unlocked && current.is_none() && !self.no_rule {
            // (lane sweep) Maher's rule: a status is a small coloured dot
            // (green met, red not yet), no circled check or cross
            let met = |ok: bool| {
                div()
                    .flex_none()
                    .size(px(20.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .size(px(6.))
                            .rounded_full()
                            .bg(if ok { success } else { p.error }),
                    )
            };
            let e = e.unwrap_or_default();
            sec = sec
                .row(row("vanity-need-members", tf("Members: {0} of {1}", &[arg(number(e.members)), arg(min_members)])).icon_el(met(members_ok)))
                .row(
                    row(
                        "vanity-need-activity",
                        tf(
                            "Activity: {0} of {1} messages from {2} of {3} members in the last {4} days",
                            &[arg(number(e.messages)), arg(min_messages), arg(number(e.authors)), arg(min_authors), arg(days)],
                        ),
                    )
                    .icon_el(met(activity_ok)),
                );
        } else {
            let mut panel = v_flex().w_full().gap(px(16.)).p(px(16.));
            if let (VanityState::Grace { .. }, Some(v)) = (state, current.as_ref()) {
                if !v.wings {
                    panel = panel.child(notice(
                        &p,
                        p.warning,
                        L::TriangleAlert,
                        tf(
                            "This server no longer meets the rule for a custom link. The link works until {0}, then the name is released. Reach {1} members and stay active to keep it.",
                            &[arg(date(ends_at.unwrap_or(now))), arg(min_members.clone())],
                        ),
                    ));
                }
            }
            // the Wings notices name the level, which is not loaded here
            if let VanityState::Paused { released_at } = state {
                panel = panel.child(notice(
                    &p,
                    p.warning,
                    L::Pause,
                    tf("The link is paused. The name stays yours until {0}. Reach level {1} again to turn it back on.", &[arg(date(released_at)), arg("")]),
                ));
            }
            let disabled = !unlocked || self.pending;
            panel = panel.child(self.code_field(&p, disabled, window, cx));

            // "New members land in"
            let s = self.state.read(cx);
            let channels: Vec<(String, String)> = s
                .store
                .servers
                .get(&self.server)
                .map(|sv| {
                    sv.channels
                        .iter()
                        .filter_map(|id| match s.store.channels.get(id) {
                            Some(v0::Channel::TextChannel {
                                name, voice: None, ..
                            }) => Some((id.clone(), format!("#{name}"))),
                            _ => None,
                        })
                        .collect()
                })
                .unwrap_or_default();
            let label = channels
                .iter()
                .find(|c| c.0 == self.channel)
                .map(|c| c.1.clone())
                .unwrap_or_else(|| t("First channel everyone can read").into_owned());
            let page = cx.entity();
            let menu = move |mut menu: SelectMenu, _: &mut Window, _: &mut gpui::App| {
                for (id, name) in std::iter::once((
                    String::new(),
                    t("First channel everyone can read").into_owned(),
                ))
                .chain(channels.iter().cloned())
                {
                    let page = page.clone();
                    menu = menu.item(SelectItem::new(name).on_click(move |_, _, cx| {
                        page.update(cx, |this, cx| {
                            this.channel = id.clone();
                            cx.notify();
                        })
                    }));
                }
                menu
            };
            panel = panel.child(
                v_flex()
                    .w_full()
                    .gap(px(8.))
                    .child(start(text(
                        t("New members land in"),
                        13.,
                        20.,
                        FontWeight::SEMIBOLD,
                        p.fg_secondary,
                    )))
                    .child(
                        div()
                            .relative()
                            .w_full()
                            .flex()
                            .when(is_rtl(), |d| d.justify_end())
                            .when(disabled, |d| d.opacity(0.5))
                            .child(parts::select(&p, "vanity-channel", label, 320., menu))
                            .when(disabled, |d| {
                                d.child(
                                    div()
                                        .id("vanity-channel-off")
                                        .absolute()
                                        .size_full()
                                        .top_0()
                                        .left_0()
                                        .occlude(),
                                )
                            }),
                    ),
            );

            if let Some(err) = self.error.clone() {
                panel = panel.child(notice(&p, p.error, L::CircleAlert, err));
            }

            // actions
            let page = cx.entity();
            let can_save = self.can_save(cx);
            let save_label = if current.is_some() {
                t("Save")
            } else {
                t("Claim link")
            };
            let mut actions = hrow().flex_wrap().gap(px(8.)).child(
                parts::button(&p, "vanity-save", save_label.into_owned(), Variant::Filled)
                    .when(!can_save, |d| d.opacity(0.5))
                    .when(can_save, |d| {
                        let page = page.clone();
                        d.on_click(move |_, _, cx| page.update(cx, |this, cx| this.save(cx)))
                    }),
            );
            if current.is_some() {
                let copy_label = if self.copied {
                    t("Copied")
                } else {
                    t("Copy link")
                };
                let copy_page = page.clone();
                actions = actions.child(
                    parts::icon_button(
                        &p,
                        "vanity-copy",
                        L::Copy,
                        copy_label.into_owned(),
                        Variant::Tonal,
                    )
                    .on_click(move |_, _, cx| copy_page.update(cx, |this, cx| this.copy(cx))),
                );
                let armed = self.armed;
                let remove_label = if armed {
                    t("Press again to remove")
                } else {
                    t("Remove")
                };
                let pending = self.pending;
                let remove_page = page.clone();
                actions = actions.child(
                    parts::button(
                        &p,
                        "vanity-remove",
                        remove_label.into_owned(),
                        if armed {
                            Variant::Danger
                        } else {
                            Variant::Text
                        },
                    )
                    .when(pending, |d| d.opacity(0.5))
                    .when(!pending, |d| {
                        d.on_click(move |_, _, cx| {
                            remove_page.update(cx, |this, cx| this.remove(cx))
                        })
                    }),
                );
            }
            panel = panel.child(actions);
            sec = sec.child(panel);
        }
        Some(sec.render(&p))
    }

    /// The web's `TextField` with the `zrzur.cc/` prefix, error and helper.
    fn code_field(
        &self,
        p: &Palette,
        disabled: bool,
        window: &Window,
        cx: &gpui::App,
    ) -> AnyElement {
        let focus = layout::focused(&self.code, window, cx);
        let problem = self.name_problem(cx);
        let hover = parts::field_border_hover();
        let border = if problem.is_some() {
            p.error
        } else if focus {
            p.accent
        } else {
            parts::field_border()
        };
        let origin = crate::ui::modals::invite_origin();
        let prefix = format!(
            "{}/",
            origin
                .trim_start_matches("https://")
                .trim_start_matches("http://")
                .trim_end_matches('/')
        );
        v_flex()
            .w_full()
            .gap(px(8.))
            .child(start(text(
                t("Link name"),
                13.,
                20.,
                FontWeight::SEMIBOLD,
                if focus { p.fg_primary } else { p.fg_secondary },
            )))
            .child(
                // a plain row: the address reads left to right in Arabic too
                div()
                    .flex()
                    .id("vanity-code")
                    .relative()
                    .w_full()
                    .min_h(px(44.))
                    .px(px(14.))
                    .gap(px(2.))
                    .items_center()
                    .rounded(px(10.))
                    .bg(p.field)
                    .border_1()
                    .border_color(border)
                    .when(!focus && problem.is_none(), |d| {
                        d.hover(move |d| d.border_color(hover))
                    })
                    .when(disabled, |d| d.opacity(0.5))
                    .text_size(px(15.))
                    .text_color(p.fg_primary)
                    .child(div().flex_none().text_color(p.fg_muted).child(prefix))
                    .child(
                        Input::new(&self.code)
                            .appearance(false)
                            .text_align(gpui::TextAlign::Left)
                            .disabled(disabled)
                            .w_full(),
                    ),
            )
            .children(problem.map(|e| layout::error_text(p, e)))
            .child(layout::helper(
                p,
                t("Letters, numbers and single hyphens. 3–32 characters."),
            ))
            .into_any_element()
    }

    fn render_invites(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let p = colors(cx);
        let page = cx.entity();
        let has_channel = self.default_channel(cx).is_some();
        let s = self.state.read(cx);
        let vanity = self.current(cx).map(|v| v.code);
        let create = {
            let page = page.clone();
            parts::icon_button(
                &p,
                "invite-create",
                L::Plus,
                t("Create invite").into_owned(),
                Variant::Filled,
            )
            .h(px(32.))
            .px(px(12.))
            .rounded(px(8.))
            .when(!has_channel, |d| {
                d.opacity(0.5).tooltip(|w, cx| {
                    crate::ui::kit::tooltip::tooltip(
                        t("Create a channel before inviting others!").into_owned(),
                    )(w, cx)
                })
            })
            .when(has_channel, |d| {
                d.on_click(move |_, w, cx| page.update(cx, |this, cx| this.create_invite(w, cx)))
            })
        };
        let mut sec = section(t("Active invites"))
            .description(t(
                "Anyone with one of these links can join. Delete a link to stop it working.",
            ))
            .aside(create);
        // the custom link has its own section
        let invites: Vec<&Invite> = self
            .invites
            .iter()
            .filter(|i| Some(&i.code) != vanity.as_ref())
            .collect();
        match self.invites_state {
            Load::Loading => {
                sec = sec.row(row("invites-loading", t("Loading invites…")).icon(L::Link))
            }
            Load::Failed => {
                sec = sec.row(
                    row("invites-failed", t("Invites couldn't be loaded"))
                        .icon(L::CircleAlert)
                        .danger(true),
                )
            }
            Load::Ready if invites.is_empty() => {
                sec = sec.row(
                    row("invites-none", t("No active invites"))
                        .icon(L::Link)
                        .description(t("Create one to bring people into this server.")),
                )
            }
            Load::Ready => {
                let now = chrono::Utc::now().timestamp();
                for inv in invites {
                    let creator = s
                        .store
                        .user(&inv.creator)
                        .or_else(|| self.creators.get(&inv.creator));
                    let url = match creator.and_then(|u| u.avatar.as_ref()) {
                        Some(f) => file_url(s, f),
                        None => user_avatar(s, &inv.creator, None),
                    };
                    let who = creator
                        .map(|u| u.display_name.clone().unwrap_or_else(|| u.username.clone()))
                        .unwrap_or_else(|| t("Unknown user").into_owned());
                    let channel = match s.store.channels.get(&inv.channel) {
                        Some(v0::Channel::TextChannel {
                            name,
                            voice: Some(_),
                            ..
                        }) => format!("\u{2068}{name}\u{2069}"),
                        Some(v0::Channel::TextChannel { name, .. }) => {
                            format!("\u{2068}#{name}\u{2069}")
                        }
                        _ => "\u{2068}#\u{2069}".to_owned(),
                    };
                    let uses = match inv.max_uses {
                        Some(max) if max > 0 => tf(
                            "{0} of {1} uses",
                            &[arg(inv.uses.to_string()), arg(max.to_string())],
                        ),
                        _ => t_args(
                            "{0, plural, =0 {Not used yet} one {# use} other {# uses}}",
                            &[("0", (inv.uses as i64).into())],
                        ),
                    };
                    let left = time_left(inv.expires, now);
                    let copy_code = inv.code.clone();
                    let delete_code = inv.code.clone();
                    let delete_page = page.clone();
                    sec = sec.row(
                        row(SharedString::from(format!("invite-{}", inv.code)), "")
                            .icon_el(
                                crate::ui::people::opens_profile(
                                    SharedString::from(format!("invite-by-{}", inv.code)),
                                    &self.state,
                                    &inv.creator,
                                    Some(&self.server),
                                    avatar(url, 32., &p, None),
                                )
                                // keeps its width, so the text stays off it
                                .flex_none(),
                            )
                            .title_extra(
                                v_flex()
                                    .min_w_0()
                                    .gap(px(2.))
                                    .when(crate::ui::is_rtl(), |d| d.items_end())
                                    .child(
                                        div()
                                            .font_family(crate::ui::reading::code_font())
                                            .text_size(px(13.))
                                            .text_color(p.fg_primary)
                                            .child(inv.code.clone()),
                                    )
                                    .child(
                                        // the maker's name opens their profile
                                        crate::ui::kit::hrow()
                                            .flex_wrap()
                                            .gap_x(px(4.))
                                            .text_size(px(13.))
                                            .line_height(px(18.))
                                            .text_color(p.fg_muted)
                                            .child(channel)
                                            .child("·")
                                            .child(crate::ui::people::opens_profile(
                                                SharedString::from(format!(
                                                    "invite-name-{}",
                                                    inv.code
                                                )),
                                                &self.state,
                                                &inv.creator,
                                                Some(&self.server),
                                                crate::ui::dir_text::auto_line(&who),
                                            ))
                                            .child("·")
                                            .child(uses)
                                            .child("·")
                                            .child(left),
                                    ),
                            )
                            .secondary(
                                parts::toolbar_button(
                                    &p,
                                    SharedString::from(format!("invite-copy-{}", inv.code)),
                                    L::Copy,
                                    18.,
                                )
                                .tooltip(|w, cx| {
                                    crate::ui::kit::tooltip::tooltip(
                                        t("Copy invite link").into_owned(),
                                    )(w, cx)
                                })
                                .on_click(move |_, _, cx| {
                                    crate::ui::modals::copy(
                                        cx,
                                        crate::ui::modals::invite_link(&copy_code),
                                    )
                                }),
                            )
                            .control(
                                parts::toolbar_button(
                                    &p,
                                    SharedString::from(format!("invite-delete-{}", inv.code)),
                                    L::Trash,
                                    18.,
                                )
                                .tooltip(|w, cx| {
                                    crate::ui::kit::tooltip::tooltip(
                                        t("Delete invite").into_owned(),
                                    )(w, cx)
                                })
                                .on_click(move |_, w, cx| {
                                    delete_page.update(cx, |this, cx| {
                                        this.ask_delete(delete_code.clone(), w, cx)
                                    })
                                }),
                            ),
                    );
                }
            }
        }
        sec.render(&p)
    }
}

/// `timeLeft(expires)` as the list says it.
fn time_left(expires: Option<i64>, now: i64) -> String {
    let Some(at) = expires else {
        return t("Never expires").into_owned();
    };
    let secs = at - now;
    if secs <= 0 {
        return t("Expired").into_owned();
    }
    let minutes = (secs + 59) / 60;
    if minutes < 60 {
        return tf("{0} min left", &[arg(minutes.to_string())]);
    }
    let hours = (secs + 3599) / 3600;
    if hours < 24 {
        return tf("{0} h left", &[arg(hours.to_string())]);
    }
    t_args(
        "{0, plural, one {# day left} other {# days left}}",
        &[("0", ((secs + DAY - 1) / DAY).into())],
    )
}

fn start(d: gpui::Div) -> gpui::Div {
    if is_rtl() { d.text_right() } else { d }
}

/// `Notice`: a 12 padded box tinted with its tone at 12 %, 13/18 text.
fn notice(p: &Palette, tone: Hsla, icon: L, s: impl Into<SharedString>) -> AnyElement {
    hrow()
        .w_full()
        .items_start()
        .gap(px(8.))
        .p(px(12.))
        .rounded(px(10.))
        .bg(tone.opacity(0.12))
        .text_size(px(13.))
        .line_height(px(18.))
        .text_color(p.fg_primary)
        .child(Icon::new(icon).size(px(18.)).text_color(tone))
        .child(start(div().flex_1().min_w_0().child(s.into())))
        .into_any_element()
}

impl Render for InvitesPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if std::mem::take(&mut self.clear_code) {
            self.code
                .update(cx, |i, cx| i.set_value(String::new(), window, cx));
        }
        let p = colors(cx);
        let s = self.state.read(cx);
        let needs: Option<Need> = missing(s, &self.server, Need::ManageServer);
        let manage = needs.is_none();
        let mut stack = page_stack();
        if let Some(vanity) = self.render_vanity(window, cx) {
            stack = stack.child(anchor(&p, "invites", None, None, needs, vanity));
        }
        if manage {
            let list = self.render_invites(cx);
            stack = stack.child(anchor(&p, "invite-list", None, None, None, list));
        }
        stack
    }
}

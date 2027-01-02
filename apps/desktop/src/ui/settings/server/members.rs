//! Members and bans, ported from the web's `pages.tsx` `MembersPage`,
//! `members/ListMembers.tsx` (with `fetchMemberPage.ts` and
//! `memberPages.ts`) and `bans/ListBans.tsx`.
//!
//! The member actions (`UserContextMenu`'s server part: edit roles,
//! timeout, kick, ban) open their dialogs through `ui/menus/hooks.rs`, like
//! every other menu.

use crate::ui::kit::select::{SelectItem, SelectMenu}; // (lane controls) the app's one select
#[allow(unused_imports)]
use crate::ui::side::Side as _;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    AnyElement, App, AppContext, Context, Entity, FontWeight, InteractiveElement, IntoElement,
    MouseButton, MouseDownEvent, ParentElement, Render, SharedString, StatefulInteractiveElement,
    Styled, Task, Window, div, prelude::FluentBuilder, px,
};
use gpui_component::{
    Icon,
    input::{InputEvent, InputState},
    v_flex,
};
use gpui_kit_assets::IconName as L;
use zrzur_core::models as v0;
use zrzur_i18n::t;

use super::layout::{self, anchor, bits, can_see_members, have, is_owner, my_ranking, page_stack};
use crate::state::AppState;
use crate::theme::Palette;
use crate::ui::avatar::{avatar, file_url, user_avatar};
use crate::ui::chat::css_colour;
use crate::ui::menus::hooks::{self, Dialog};
use crate::ui::settings::parts::{self, Variant, hrow, row, section, text};
use crate::ui::{api_call, arg, colors, is_rtl, tf};

/// How many rows show before "Show more".
const PAGE: usize = 50;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Sort {
    Newest,
    Oldest,
    Name,
}

/// Where a list stands (`query.isLoading` / `isError` / data).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Load {
    Loading,
    Failed,
    Ready,
}

pub struct MembersPage {
    state: Entity<AppState>,
    server: String,

    // ---- members
    /// The loaded pages, each member once, in page order.
    loaded: Vec<v0::Member>,
    users: HashMap<String, v0::User>,
    /// The next page's `after` (none: everything is loaded).
    next: Option<String>,
    members: Load,
    fetching_next: bool,
    search: Entity<InputState>,
    /// The search as sent to the server (300 ms after typing stops).
    term: String,
    /// Members the server found for `term`.
    found: Vec<v0::Member>,
    search_timer: Option<Task<()>>,
    role: String,
    sort: Sort,
    shown: usize,

    // ---- bans
    bans: Vec<(v0::ServerBan, Option<v0::BannedUser>)>,
    bans_state: Load,
    ban_filter: Entity<InputState>,

    _subs: Vec<gpui::Subscription>,
}

/// `anyTextMatches`' folding: case, and Arabic letter forms (hamza seats,
/// alef maqsura, taa marbuta, tatweel and harakat).
pub fn fold(s: &str) -> String {
    s.chars()
        .filter(|c| !matches!(*c as u32, 0x064B..=0x065F | 0x0670 | 0x0640))
        .map(|c| match c {
            'أ' | 'إ' | 'آ' | 'ٱ' => 'ا',
            'ى' | 'ئ' => 'ي',
            'ة' => 'ه',
            'ؤ' => 'و',
            c => c,
        })
        .flat_map(|c| c.to_lowercase())
        .collect()
}

pub fn any_text_matches(texts: &[Option<&str>], q: &str) -> bool {
    let q = fold(q.trim());
    texts.iter().flatten().any(|t| fold(t).contains(&q))
}

/// Seconds since 1970 of an API timestamp.
pub fn unix(ts: &impl serde::Serialize) -> i64 {
    serde_json::to_value(ts)
        .ok()
        .and_then(|v| {
            v.as_str()
                .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
        })
        .map(|d| d.timestamp())
        .unwrap_or(0)
}

/// `Intl.DateTimeFormat(locale, { dateStyle: "medium" })`.
pub fn date(unix: i64) -> String {
    crate::ui::time::timestamp(unix, zrzur_markdown::TimestampStyle::LongDate)
        .trim()
        .to_owned()
}

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

impl MembersPage {
    pub fn new(
        state: Entity<AppState>,
        server: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search = cx.new(|cx| {
            InputState::new(window, cx).placeholder(t("Search by name or ID").into_owned())
        });
        let ban_filter = cx.new(|cx| {
            InputState::new(window, cx).placeholder(t("Search by name or reason").into_owned())
        });
        let subs = vec![
            cx.subscribe_in(
                &search,
                window,
                |this: &mut Self, _, ev: &InputEvent, _, cx| {
                    if let InputEvent::Change = ev {
                        this.typed(cx)
                    }
                },
            ),
            cx.observe(&ban_filter, |_, _, cx| cx.notify()),
            cx.observe(&state, |_, _, cx| cx.notify()),
            // debug: `members-search <text>`, `members-role <id|all>`,
            // `members-sort newest|oldest|name`, `members-more`,
            // `members-menu <user>`, `members-remove-role <user> <role>`,
            // `members-unban <user>`, `members-ban-search <text>`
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
            loaded: vec![],
            users: HashMap::new(),
            next: None,
            members: Load::Loading,
            fetching_next: false,
            search,
            term: String::new(),
            found: vec![],
            search_timer: None,
            role: String::new(),
            sort: Sort::Newest,
            shown: PAGE,
            bans: vec![],
            bans_state: Load::Loading,
            ban_filter,
            _subs: subs,
        };
        let s = page.state.read(cx);
        let (see, ban) = (
            can_see_members(s, &page.server),
            have(s, &page.server, bits::BAN_MEMBERS),
        );
        if see {
            page.fetch_page(None, cx);
        }
        if ban {
            page.load_bans(cx);
        }
        page
    }

    fn dev(&mut self, name: &str, arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        match name {
            "members-search" => self
                .search
                .update(cx, |i, cx| i.set_value(arg.to_owned(), window, cx)),
            "members-role" => {
                self.role = if arg == "all" {
                    String::new()
                } else {
                    arg.to_owned()
                };
                self.shown = PAGE;
                cx.notify();
            }
            "members-sort" => {
                self.sort = match arg {
                    "oldest" => Sort::Oldest,
                    "name" => Sort::Name,
                    _ => Sort::Newest,
                };
                cx.notify();
            }
            "members-more" => self.show_more(cx),
            "members-menu" => {
                // `someone`: any other member
                let me = self
                    .state
                    .read(cx)
                    .store
                    .me()
                    .map(|u| u.id.clone())
                    .unwrap_or_default();
                if let Some(m) = self
                    .loaded
                    .iter()
                    .find(|m| m.id.user == arg || (arg == "someone" && m.id.user != me))
                    .cloned()
                {
                    let at = gpui::point(px(600.), px(300.));
                    Self::open_menu(&self.state, &self.server, m, at, window, cx);
                }
            }
            "members-remove-role" => {
                let mut it = arg.split_whitespace();
                if let (Some(user), Some(role)) = (it.next(), it.next()) {
                    self.remove_role(user.to_owned(), role.to_owned(), cx);
                }
            }
            "members-unban" => {
                if let Some(i) = self.bans.iter().position(|b| b.0.id.user == arg) {
                    self.ask_unban(i, window, cx);
                }
            }
            "members-ban-search" => self
                .ban_filter
                .update(cx, |i, cx| i.set_value(arg.to_owned(), window, cx)),
            _ => {}
        }
    }

    // ------------------------------------------------------------- loading

    /// `fetchMemberPage`: a page of 1000, `after` the last one.
    fn fetch_page(&mut self, after: Option<String>, cx: &mut Context<Self>) {
        let server = self.server.clone();
        let after2 = after.clone();
        let first = after.is_none();
        self.fetching_next = !first;
        api_call(
            &self.state,
            cx,
            move |api| async move {
                api.members_page::<v0::AllMemberResponse>(&server, 1000, after2.as_deref())
                    .await
            },
            move |this: &mut Self, r, cx| {
                this.fetching_next = false;
                match r {
                    Ok(page) => {
                        for u in page.users {
                            this.users.insert(u.id.clone(), u);
                        }
                        let seen: HashSet<String> =
                            this.loaded.iter().map(|m| m.id.user.clone()).collect();
                        this.loaded.extend(
                            page.members
                                .into_iter()
                                .filter(|m| !seen.contains(&m.id.user)),
                        );
                        this.next = page.next;
                        this.members = Load::Ready;
                    }
                    Err(e) if first => {
                        log::warn!("members: {e}");
                        this.members = Load::Failed;
                    }
                    Err(e) => this.state.update(cx, |s, cx| s.show_error(e, cx)),
                }
                cx.notify();
            },
        );
    }

    fn typed(&mut self, cx: &mut Context<Self>) {
        self.shown = PAGE;
        self.search_timer = Some(cx.spawn(
            async move |this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
                cx.background_executor()
                    .timer(Duration::from_millis(300))
                    .await;
                let _ = this.update(cx, |this, cx| this.send_search(cx));
            },
        ));
        cx.notify();
    }

    /// `needsServerSearch`: two characters or more while pages are missing.
    fn send_search(&mut self, cx: &mut Context<Self>) {
        let term = self.search.read(cx).value().trim().to_owned();
        if term == self.term {
            return;
        }
        self.term = term.clone();
        if !(self.next.is_some() && term.chars().count() >= 2) {
            return;
        }
        let server = self.server.clone();
        api_call(
            &self.state,
            cx,
            move |api| async move { api.query_members(&server, &term).await },
            |this: &mut Self, r, cx| {
                if let Ok(found) = r {
                    for u in found.users {
                        this.users.entry(u.id.clone()).or_insert(u);
                    }
                    this.found = found.members;
                    cx.notify();
                }
            },
        );
    }

    fn show_more(&mut self, cx: &mut Context<Self>) {
        let count = self.filtered(cx).len();
        self.shown += PAGE;
        // near the end of what is loaded: fetch the next page
        if self.shown >= count && !self.fetching_next {
            if let Some(next) = self.next.clone() {
                self.fetch_page(Some(next), cx);
            }
        }
        cx.notify();
    }

    fn load_bans(&mut self, cx: &mut Context<Self>) {
        let server = self.server.clone();
        api_call(
            &self.state,
            cx,
            move |api| async move { api.bans(&server).await },
            |this: &mut Self, r, cx| {
                match r {
                    Ok(list) => {
                        let users: HashMap<String, v0::BannedUser> =
                            list.users.into_iter().map(|u| (u.id.clone(), u)).collect();
                        this.bans = list
                            .bans
                            .into_iter()
                            .map(|b| {
                                let u = users.get(&b.id.user).cloned();
                                (b, u)
                            })
                            .collect();
                        this.bans_state = Load::Ready;
                    }
                    Err(e) => {
                        log::warn!("bans: {e}");
                        this.bans_state = Load::Failed;
                    }
                }
                cx.notify();
            },
        );
    }

    // ------------------------------------------------------------- members

    /// A member as the store knows it now (live updates), else as loaded.
    fn current<'a>(&'a self, s: &'a AppState, m: &'a v0::Member) -> &'a v0::Member {
        s.store.member(&self.server, &m.id.user).unwrap_or(m)
    }

    fn user<'a>(&'a self, s: &'a AppState, id: &str) -> Option<&'a v0::User> {
        s.store.user(id).or_else(|| self.users.get(id))
    }

    /// `mergeMembers(pages, found)` filtered by role and search, sorted.
    fn filtered(&self, cx: &App) -> Vec<v0::Member> {
        let s = self.state.read(cx);
        let q = self.search.read(cx).value().trim().to_owned();
        let mut seen = HashSet::new();
        let found: &[v0::Member] = if q.is_empty() { &[] } else { &self.found };
        let mut list: Vec<v0::Member> = self
            .loaded
            .iter()
            .chain(found.iter())
            .filter(|m| seen.insert(m.id.user.clone()))
            .map(|m| self.current(s, m).clone())
            .filter(|m| {
                if !self.role.is_empty() && !m.roles.contains(&self.role) {
                    return false;
                }
                if q.is_empty() {
                    return true;
                }
                let u = self.user(s, &m.id.user);
                any_text_matches(
                    &[
                        m.nickname
                            .as_deref()
                            .or(u.and_then(|u| u.display_name.as_deref())),
                        u.map(|u| u.username.as_str()),
                    ],
                    &q,
                ) || m.id.user.eq_ignore_ascii_case(&q)
            })
            .collect();
        let name = |m: &v0::Member| {
            let u = self.user(s, &m.id.user);
            fold(
                m.nickname
                    .as_deref()
                    .or(u.and_then(|u| u.display_name.as_deref()))
                    .or(u.map(|u| u.username.as_str()))
                    .unwrap_or(""),
            )
        };
        match self.sort {
            Sort::Name => list.sort_by_cached_key(|m| name(m)),
            Sort::Oldest => list.sort_by_key(|m| unix(&m.joined_at)),
            Sort::Newest => list.sort_by_key(|m| std::cmp::Reverse(unix(&m.joined_at))),
        }
        list
    }

    /// A member's ranking: its best role (the owner above all).
    fn ranking(s: &AppState, server: &str, m: &v0::Member) -> i64 {
        let Some(sv) = s.store.servers.get(server) else {
            return i64::MAX;
        };
        if sv.owner == m.id.user {
            return i64::MIN;
        }
        m.roles
            .iter()
            .filter_map(|r| sv.roles.get(r))
            .map(|r| r.rank)
            .min()
            .unwrap_or(i64::MAX)
    }

    /// `member.inferiorTo(server.member)`.
    fn inferior(s: &AppState, server: &str, m: &v0::Member) -> bool {
        Self::ranking(s, server, m) > my_ranking(s, server)
    }

    /// `canEditMember`: the owner changes anyone's roles; with Assign roles
    /// your own and those below your highest role.
    fn can_edit(s: &AppState, server: &str, m: &v0::Member) -> bool {
        let owner = s
            .store
            .servers
            .get(server)
            .map(|sv| sv.owner.as_str())
            .unwrap_or_default();
        let me = s.store.me.as_deref().unwrap_or_default();
        is_owner(s, server)
            || (have(s, server, bits::ASSIGN_ROLES)
                && m.id.user != owner
                && (m.id.user == me || Self::inferior(s, server, m)))
    }

    fn remove_role(&mut self, user: String, role: String, cx: &mut Context<Self>) {
        let s = self.state.read(cx);
        let Some(m) = self
            .loaded
            .iter()
            .chain(self.found.iter())
            .find(|m| m.id.user == user)
        else {
            return;
        };
        let roles: Vec<String> = self
            .current(s, m)
            .roles
            .iter()
            .filter(|r| **r != role)
            .cloned()
            .collect();
        let server = self.server.clone();
        let data = v0::DataMemberEdit {
            nickname: None,
            pronouns: None,
            avatar: None,
            roles: Some(roles),
            timeout: None,
            can_publish: None,
            can_receive: None,
            voice_channel: None,
            remove: vec![],
        };
        api_call(
            &self.state,
            cx,
            move |api| async move { api.edit_member(&server, &user, &data).await },
            |this: &mut Self, r, cx| {
                match r {
                    Ok(member) => {
                        for m in this.loaded.iter_mut().chain(this.found.iter_mut()) {
                            if m.id.user == member.id.user {
                                *m = member.clone();
                            }
                        }
                    }
                    Err(e) => this.state.update(cx, |s, cx| s.show_error(e, cx)),
                }
                cx.notify();
            },
        );
    }

    /// The member's actions (`UserContextMenu`: the profile, then the
    /// server part).
    fn open_menu(
        state: &Entity<AppState>,
        server: &str,
        loaded: v0::Member,
        at: gpui::Point<gpui::Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) {
        use crate::ui::menus::{Build, Entry, Item, Menu, open_at};
        let (st, sid) = (state.clone(), server.to_owned());
        let build: Build = Rc::new(move |_, cx| {
            let s = st.read(cx);
            let uid = loaded.id.user.clone();
            let m = s.store.member(&sid, &uid).unwrap_or(&loaded);
            let me = s.store.me.clone().unwrap_or_default();
            let mut out: Vec<Entry> = Vec::new();
            {
                let (st, sid, uid) = (st.clone(), sid.clone(), uid.clone());
                out.push(
                    Item::new("member-profile", t("Profile").into_owned())
                        .icon("person")
                        .on(move |w, cx| {
                            hooks::open(
                                Dialog::UserProfile {
                                    user: uid.clone(),
                                    server: Some(sid.clone()),
                                },
                                w,
                                cx,
                                &st,
                            )
                        })
                        .into(),
                );
            }
            if Self::can_edit(s, &sid, m) {
                out.push(Entry::Divider);
                let (st, sid, uid) = (st.clone(), sid.clone(), uid.clone());
                out.push(
                    Item::new("member-roles", t("Edit roles").into_owned())
                        .icon("assignment_ind")
                        .on(move |w, cx| {
                            hooks::open(
                                Dialog::UserProfileRoles {
                                    server: sid.clone(),
                                    user: uid.clone(),
                                },
                                w,
                                cx,
                                &st,
                            )
                        })
                        .into(),
                );
            }
            let me_ = uid == me;
            let inferior = Self::inferior(s, &sid, m);
            let timed_out = m.timeout.as_ref().is_some_and(|t| unix(t) > now());
            let can_timeout = !me_ && have(s, &sid, bits::TIMEOUT_MEMBERS) && inferior;
            let can_kick = !me_ && have(s, &sid, bits::KICK_MEMBERS) && inferior;
            let can_ban = !me_ && have(s, &sid, bits::BAN_MEMBERS) && inferior;
            if can_timeout || can_kick || can_ban {
                out.push(Entry::Divider);
            }
            let mut actions: Vec<(&'static str, &'static str, &'static str, Dialog)> = vec![];
            if can_timeout && !timed_out {
                actions.push((
                    "member-timeout",
                    "Timeout member",
                    "schedule",
                    Dialog::TimeoutMember {
                        server: sid.clone(),
                        user: uid.clone(),
                    },
                ));
            }
            if can_timeout && timed_out {
                actions.push((
                    "member-untimeout",
                    "Remove timeout",
                    "timer_off",
                    Dialog::RemoveTimeout {
                        server: sid.clone(),
                        user: uid.clone(),
                    },
                ));
            }
            if can_kick {
                actions.push((
                    "member-kick",
                    "Kick member",
                    "person_remove",
                    Dialog::KickMember {
                        server: sid.clone(),
                        user: uid.clone(),
                    },
                ));
            }
            if can_ban {
                actions.push((
                    "member-ban",
                    "Ban member",
                    "gavel",
                    Dialog::BanMember {
                        server: sid.clone(),
                        user: uid.clone(),
                    },
                ));
            }
            for (id, label, icon, d) in actions {
                let st = st.clone();
                out.push(
                    Item::new(id, t(label).into_owned())
                        .icon(icon)
                        .destructive()
                        .on(move |w, cx| hooks::open(d.clone(), w, cx, &st))
                        .into(),
                );
            }
            Menu::new(out)
        });
        open_at(at, Some(state), build, window, cx);
    }

    // ------------------------------------------------------------- bans

    fn ask_unban(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some((ban, user)) = self.bans.get(index).cloned() else {
            return;
        };
        let name = user
            .as_ref()
            .map(|u| u.username.clone())
            .unwrap_or_else(|| crate::ui::people::name(self.state.read(cx), &ban.id.user, None));
        let page = cx.entity().downgrade();
        let state = self.state.clone();
        let server = self.server.clone();
        layout::confirm(
            window,
            cx,
            t("Lift this ban?").into_owned(),
            tf("{0} can join the server again.", &[arg(name)]),
            t("Unban").into_owned(),
            false,
            move |dialog, window, cx| {
                let (server, user, page) = (server.clone(), ban.id.user.clone(), page.clone());
                let gone = user.clone();
                layout::confirm_call(
                    &state,
                    dialog,
                    window,
                    cx,
                    move |api| async move { api.unban(&server, &user).await },
                    move |cx| {
                        let _ = page.update(cx, |this, cx| {
                            this.bans.retain(|b| b.0.id.user != gone);
                            cx.notify();
                        });
                    },
                );
            },
        );
    }

    // ------------------------------------------------------------- render

    fn render_members(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let p = colors(cx);
        let list = self.filtered(cx);
        let page = cx.entity();
        let s = self.state.read(cx);
        let Some(sv) = s.store.servers.get(&self.server) else {
            return div().into_any_element();
        };
        let total = self.loaded.len().max(sv.approximate_member_count);

        // toolbar: search, role filter, sort
        let mut roles: Vec<(String, String, i64)> = sv
            .roles
            .iter()
            .map(|(id, r)| (id.clone(), r.name.clone(), r.rank))
            .collect();
        roles.sort_by(|a, b| a.2.cmp(&b.2).then(a.0.cmp(&b.0)));
        let role_label = roles
            .iter()
            .find(|r| r.0 == self.role)
            .map(|r| r.1.clone())
            .unwrap_or_else(|| t("All roles").into_owned());
        let role_menu = {
            let page = page.clone();
            move |mut menu: SelectMenu, _: &mut Window, _: &mut gpui::App| {
                for (id, name) in std::iter::once((String::new(), t("All roles").into_owned()))
                    .chain(roles.iter().map(|r| (r.0.clone(), r.1.clone())))
                {
                    let page = page.clone();
                    menu = menu.item(SelectItem::new(name).on_click(move |_, _, cx| {
                        page.update(cx, |this, cx| {
                            this.role = id.clone();
                            this.shown = PAGE;
                            cx.notify();
                        })
                    }));
                }
                menu
            }
        };
        let sorts = [
            (Sort::Newest, t("Newest first").into_owned()),
            (Sort::Oldest, t("Oldest first").into_owned()),
            (Sort::Name, t("Name A–Z").into_owned()),
        ];
        let sort_label = sorts
            .iter()
            .find(|x| x.0 == self.sort)
            .map(|x| x.1.clone())
            .unwrap_or_default();
        let sort_menu = {
            let page = page.clone();
            move |mut menu: SelectMenu, _: &mut Window, _: &mut gpui::App| {
                for (v, label) in sorts.iter().cloned() {
                    let page = page.clone();
                    menu = menu.item(SelectItem::new(label).on_click(move |_, _, cx| {
                        page.update(cx, |this, cx| {
                            this.sort = v;
                            cx.notify();
                        })
                    }));
                }
                menu
            }
        };
        let toolbar = hrow()
            .w_full()
            .gap(px(8.))
            .pt(px(12.))
            .px(px(12.))
            .pb(px(8.))
            // a narrow window: the search on its own line, the choices below
            .when(crate::ui::screens::phone(), |d| d.flex_wrap())
            .child(
                div()
                    .map(|d| {
                        if crate::ui::screens::phone() {
                            d.w_full()
                        } else {
                            d.flex_1()
                        }
                    })
                    .min_w_0()
                    .child(layout::field(
                        &p,
                        "members-search",
                        None,
                        &self.search,
                        None,
                        window,
                        cx,
                    )),
            )
            .child(parts::select(
                &p,
                "members-role",
                role_label,
                if crate::ui::screens::phone() {
                    158.
                } else {
                    180.
                },
                role_menu,
            ))
            .child(parts::select(
                &p,
                "members-sort",
                sort_label,
                if crate::ui::screens::phone() {
                    158.
                } else {
                    180.
                },
                sort_menu,
            ));

        let mut body = v_flex().w_full().child(toolbar);
        match self.members {
            Load::Loading => {
                body = body.child(row("members-loading", t("Loading members…")).icon(L::Users))
            }
            Load::Failed => {
                body = body.child(
                    row("members-failed", t("Members couldn't be loaded"))
                        .icon(L::CircleAlert)
                        .danger(true),
                )
            }
            Load::Ready if list.is_empty() => {
                body = body.child(row("members-none", t("No member matches")).icon(L::Search))
            }
            Load::Ready => {
                body = body.child(columns(
                    hrow()
                        .w_full()
                        .gap(px(12.))
                        .py(px(4.))
                        .px(px(12.))
                        .text_size(px(12.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.fg_muted),
                    start_text(t("Name")).into_any_element(),
                    start_text(t("Member since")).into_any_element(),
                    start_text(t("Joined Zrzur")).into_any_element(),
                    start_text(t("Roles")).into_any_element(),
                    div().into_any_element(),
                ));
                for m in list.iter().take(self.shown) {
                    body = body.child(self.member_row(&p, s, m, &page, cx));
                }
                let more = list.len() > self.shown;
                if more || self.next.is_some() {
                    let label = if more {
                        tf(
                            "Show more ({0})",
                            &[arg((list.len() - self.shown).to_string())],
                        )
                    } else {
                        t("Load more members").into_owned()
                    };
                    let busy = self.fetching_next;
                    let page = page.clone();
                    body = body.child(
                        div().w_full().pt(px(8.)).px(px(12.)).pb(px(12.)).child(
                            parts::button(&p, "members-more", label, Variant::Tonal)
                                .w_full()
                                .h(px(36.))
                                .rounded(px(8.))
                                .when(busy, |d| d.opacity(0.5))
                                .when(!busy, |d| {
                                    d.on_click(move |_, _, cx| {
                                        page.update(cx, |this, cx| this.show_more(cx))
                                    })
                                }),
                        ),
                    );
                }
            }
        }
        section(tf("{0} in total", &[arg(total.to_string())]))
            .child(body)
            .render(&p)
    }

    fn member_row(
        &self,
        p: &Palette,
        s: &AppState,
        m: &v0::Member,
        page: &Entity<Self>,
        cx: &App,
    ) -> AnyElement {
        let sv = &s.store.servers[&self.server];
        let uid = m.id.user.clone();
        let user = self.user(s, &uid);
        let name = m
            .nickname
            .clone()
            .or_else(|| user.and_then(|u| u.display_name.clone()))
            .or_else(|| user.map(|u| u.username.clone()))
            .unwrap_or_else(|| crate::ui::people::name(s, &uid, Some(&self.server)));
        let url = match m.avatar.as_ref().or(user.and_then(|u| u.avatar.as_ref())) {
            Some(f) => file_url(s, f),
            None => user_avatar(s, &uid, Some(&self.server)),
        };
        let handle = user
            .map(|u| {
                format!(
                    "{}{}",
                    u.username,
                    zrzur_logic::common::user_tag::user_tag(Some(u.discriminator.as_str()), false)
                )
            })
            .unwrap_or_default();
        let until = m.timeout.as_ref().map(unix).filter(|t| *t > now());
        let warning = p.warning;
        let owner = sv.owner == uid;
        let is_bot = user.is_some_and(|u| u.bot.is_some());

        let who = hrow()
            .gap(px(10.))
            .items_center()
            .min_w_0()
            .child(crate::ui::profile::worn::around(
                s,
                &uid,
                36.,
                "member-row",
                avatar(url, 36., p, None).into_any_element(),
                cx,
            ))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        hrow()
                            .gap(px(6.))
                            .items_center()
                            .min_w_0()
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(14.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.fg_primary)
                                    .child(crate::ui::dir_text::auto_one(&name)),
                            )
                            // (lane badges) ListMembers.tsx: `BotLabel` and `BadgeMark id="server_owner" size="xs" mode="hover"`
                            .when(is_bot, |d| {
                                d.child(crate::ui::profile::bot_label(
                                    user.is_some_and(|u| u.official_bot),
                                    user.and_then(|u| u.bot.as_ref())
                                        .is_some_and(|b| b.verified),
                                    &uid,
                                ))
                            })
                            .when(owner, |d| {
                                d.children(crate::ui::profile::badges::mark_hover(
                                    "server_owner",
                                    16.,
                                    &uid,
                                ))
                            }),
                    )
                    .child(
                        hrow()
                            .gap(px(6.))
                            .items_center()
                            .text_size(px(12.))
                            .text_color(p.fg_muted)
                            .child(div().min_w_0().truncate().child(handle))
                            .when_some(until, |d, until| {
                                let tip = tf("Timed out until {0}", &[arg(date(until))]);
                                d.child(
                                    hrow()
                                        .id(SharedString::from(format!("timed-{uid}")))
                                        .flex_none()
                                        .gap(px(3.))
                                        .items_center()
                                        .text_color(warning)
                                        .tooltip(move |w, cx| {
                                            crate::ui::kit::tooltip::tooltip(tip.clone())(w, cx)
                                        })
                                        .child(Icon::new(L::Clock).size(px(12.)))
                                        .child(t("Timed out").into_owned()),
                                )
                            }),
                    ),
            );
        // the picture and the name open the profile, as anywhere else
        let who = crate::ui::people::opens_profile(
            SharedString::from(format!("member-who-{uid}")),
            &self.state,
            &uid,
            Some(&self.server),
            who,
        );

        // roles, best first
        let mut ordered: Vec<(&String, &v0::Role)> = m
            .roles
            .iter()
            .filter_map(|r| sv.roles.get(r).map(|role| (r, role)))
            .collect();
        ordered.sort_by(|a, b| a.1.rank.cmp(&b.1.rank).then(a.0.cmp(b.0)));
        let editable = Self::can_edit(s, &self.server, m);
        let mut roles = hrow().flex_wrap().items_center().gap(px(4.)).min_w_0();
        for (rid, role) in ordered {
            let dot = role
                .colour
                .as_deref()
                .and_then(css_colour)
                .unwrap_or(p.fg_muted);
            // a bot's own role is not taken away here
            let managed = role.owner.is_some();
            let remove = (editable && !managed).then(|| {
                let (page, uid, rid) = (page.clone(), uid.clone(), rid.clone());
                let (danger, hover) = (p.error, p.hover);
                let tip = tf("Remove {0}", &[arg(role.name.clone())]);
                div()
                    .id(SharedString::from(format!("chip-x-{uid}-{rid}")))
                    .flex_none()
                    .size(px(16.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(4.)) // (lane buttons) no icon in a circle
                    .cursor_pointer()
                    .text_color(p.fg_muted)
                    .hover(move |d| d.text_color(danger).bg(hover))
                    .tooltip(crate::ui::kit::tooltip::tooltip(tip.clone()))
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        page.update(cx, |this, cx| {
                            this.remove_role(uid.clone(), rid.clone(), cx)
                        })
                    })
                    .child(Icon::new(L::X).size(px(12.)))
            });
            roles = roles.child(
                hrow()
                    .flex_none()
                    .h(px(24.))
                    .px(px(8.))
                    .gap(px(5.))
                    .items_center()
                    .max_w(px(160.))
                    .rounded(px(12.))
                    .bg(p.field)
                    .border_1()
                    .border_color(parts::border_subtle())
                    .text_size(px(12.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(p.fg_primary)
                    .child(div().flex_none().size(px(10.)).rounded_full().bg(dot))
                    .child(div().min_w_0().truncate().child(role.name.clone()))
                    .children(remove),
            );
        }
        if editable {
            let (st, sid, uid2) = (self.state.clone(), self.server.clone(), uid.clone());
            let hover_fg = p.fg_primary;
            roles = roles.child(
                div()
                    .id(SharedString::from(format!("add-role-{uid}")))
                    .flex_none()
                    .size(px(24.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(12.))
                    .border_1()
                    .border_dashed()
                    .border_color(parts::border_subtle())
                    .text_color(p.fg_secondary)
                    .cursor_pointer()
                    .hover(move |d| d.text_color(hover_fg))
                    .tooltip(crate::ui::kit::tooltip::tooltip(
                        t("Edit roles").into_owned(),
                    ))
                    .on_click(move |_, w, cx| {
                        hooks::open(
                            Dialog::UserProfileRoles {
                                server: sid.clone(),
                                user: uid2.clone(),
                            },
                            w,
                            cx,
                            &st,
                        )
                    })
                    .child(Icon::new(L::Plus).size(px(14.))),
            );
        }

        let more = user.is_some().then(|| {
            let (st, sid, member) = (self.state.clone(), self.server.clone(), m.clone());
            parts::toolbar_button(
                p,
                SharedString::from(format!("member-more-{uid}")),
                L::Ellipsis,
                18.,
            )
            .rounded(px(6.))
            .tooltip(crate::ui::kit::tooltip::tooltip(
                t("Member actions").into_owned(),
            ))
            .on_mouse_down(MouseButton::Left, move |ev: &MouseDownEvent, w, cx| {
                cx.stop_propagation();
                Self::open_menu(&st, &sid, member.clone(), ev.position, w, cx)
            })
            .into_any_element()
        });

        let hover = p.hover;
        let menu_target = user
            .is_some()
            .then(|| (self.state.clone(), self.server.clone(), m.clone()));
        let line = hrow()
            .id(SharedString::from(format!("member-{uid}")))
            .relative()
            .w_full()
            .min_h(px(56.))
            .py(px(6.))
            .px(px(12.))
            .gap(px(12.))
            .items_center()
            // (lane detailA) a row's radius on the hover fill
            .rounded(px(crate::ui::kit::shape::SM))
            .hover(move |d| d.bg(hover))
            .when_some(menu_target, |d, (st, sid, member)| {
                d.on_mouse_down(MouseButton::Right, move |ev: &MouseDownEvent, w, cx| {
                    Self::open_menu(&st, &sid, member.clone(), ev.position, w, cx)
                })
            })
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .h(px(1.))
                    .bg(parts::border_subtle()),
            );
        columns(
            line,
            who.into_any_element(),
            muted(p, date(unix(&m.joined_at))).into_any_element(),
            muted(p, date(crate::ui::time::ulid_ms(&uid) / 1000)).into_any_element(),
            roles.into_any_element(),
            div()
                .flex()
                .justify_center()
                .children(more)
                .into_any_element(),
        )
    }

    fn render_bans(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let p = colors(cx);
        let q = self.ban_filter.read(cx).value().trim().to_owned();
        let shown: Vec<usize> = (0..self.bans.len())
            .filter(|i| {
                let (b, u) = &self.bans[*i];
                q.is_empty()
                    || any_text_matches(
                        &[u.as_ref().map(|u| u.username.as_str()), b.reason.as_deref()],
                        &q,
                    )
            })
            .collect();
        let search = div()
            .w_full()
            .pt(px(12.))
            .px(px(12.))
            .pb(px(4.))
            .child(layout::field(
                &p,
                "bans-search",
                None,
                &self.ban_filter,
                None,
                window,
                cx,
            ));
        let mut sec = section(t("Banned members")).child(search);
        match self.bans_state {
            Load::Loading => sec = sec.row(row("bans-loading", t("Loading bans…")).icon(L::Hammer)),
            Load::Failed => {
                sec = sec.row(
                    row("bans-failed", t("Bans couldn't be loaded"))
                        .icon(L::CircleAlert)
                        .danger(true),
                )
            }
            Load::Ready if self.bans.is_empty() => {
                sec = sec.row(
                    row("bans-none", t("No one is banned"))
                        .icon(L::Hammer)
                        .description(t("People you ban from the member list show up here.")),
                )
            }
            Load::Ready if shown.is_empty() => {
                sec = sec.row(row("bans-nomatch", t("No ban matches that search")).icon(L::Search))
            }
            Load::Ready => {
                let page = cx.entity();
                let s = self.state.read(cx);
                for i in shown {
                    let (ban, user) = &self.bans[i];
                    let url = user
                        .as_ref()
                        .and_then(|u| u.avatar.as_ref())
                        .and_then(|f| file_url(s, f))
                        .or_else(|| user_avatar(s, &ban.id.user, None));
                    let name = user
                        .as_ref()
                        .map(|u| u.username.clone())
                        .unwrap_or_else(|| crate::ui::people::name(s, &ban.id.user, None));
                    let tag = user
                        .as_ref()
                        .map(|u| {
                            zrzur_logic::common::user_tag::user_tag(
                                Some(u.discriminator.as_str()),
                                false,
                            )
                        })
                        .unwrap_or_default();
                    let reason = ban
                        .reason
                        .clone()
                        .filter(|r| !r.is_empty())
                        .unwrap_or_else(|| t("No reason given").into_owned());
                    let page = page.clone();
                    sec = sec.row(
                        row(SharedString::from(format!("ban-{}", ban.id.user)), name)
                            .icon_el(avatar(url, 32., &p, None))
                            .person(crate::ui::people::profile_click(
                                &self.state,
                                &ban.id.user,
                                None,
                            ))
                            .title_extra(
                                text(tag, 14., 20., FontWeight::NORMAL, p.fg_muted)
                                    .space_start(px(-6.)),
                            )
                            .description(reason)
                            .control(
                                parts::button(
                                    &p,
                                    SharedString::from(format!("unban-{}", ban.id.user)),
                                    t("Unban").into_owned(),
                                    Variant::Tonal,
                                )
                                .h(px(32.))
                                .px(px(12.))
                                .rounded(px(8.))
                                .on_click(move |_, w, cx| {
                                    page.update(cx, |this, cx| this.ask_unban(i, w, cx))
                                }),
                            ),
                    );
                }
            }
        }
        sec.render(&p)
    }
}

/// The list's columns: name 2fr (≥200), 120, 120, roles 2fr (≥160), 36.
fn columns<E: ParentElement + IntoElement>(
    line: E,
    who: AnyElement,
    joined: AnyElement,
    zrzur: AnyElement,
    roles: AnyElement,
    more: AnyElement,
) -> AnyElement {
    // a narrow window: who and their roles; the dates are on the profile
    if crate::ui::screens::phone() {
        return line
            .child(div().flex_1().min_w(px(130.)).child(who))
            .child(div().flex_none().w(px(110.)).child(roles))
            .child(div().flex_none().w(px(36.)).child(more))
            .into_any_element();
    }
    line.child(div().flex_1().min_w(px(200.)).child(who))
        .child(div().flex_none().w(px(120.)).child(joined))
        .child(div().flex_none().w(px(120.)).child(zrzur))
        .child(div().flex_1().min_w(px(160.)).child(roles))
        .child(div().flex_none().w(px(36.)).child(more))
        .into_any_element()
}

fn start_text(s: impl Into<SharedString>) -> gpui::Div {
    let d = div().child(s.into());
    if is_rtl() { d.text_right() } else { d }
}

fn muted(p: &Palette, s: impl Into<SharedString>) -> gpui::Div {
    start_text(s).text_size(px(13.)).text_color(p.fg_secondary)
}

impl Render for MembersPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let s = self.state.read(cx);
        let (see, bans) = (
            can_see_members(s, &self.server),
            have(s, &self.server, bits::BAN_MEMBERS),
        );
        let mut stack = page_stack();
        if see {
            let el = self.render_members(window, cx);
            stack = stack.child(anchor(&p, "members", None, None, None, el));
        }
        if bans {
            let el = self.render_bans(window, cx);
            stack = stack.child(anchor(&p, "bans", None, None, None, el));
        }
        stack
    }
}

//! (lane dlgsrv) Getting around and first steps, ported from the web's
//! `components/modal/modals`:
//!
//! | web                                   | here                         |
//! |---------------------------------------|------------------------------|
//! | `QuickSwitcher.tsx` (Ctrl+K)          | [`open_quick_switcher`]      |
//! | `keybinds/quickSwitch.ts`             | `zrzur_logic::keybinds::quick_switch` (+ [`Entry`]) |
//! | `keybinds/recentPlaces.ts`            | `zrzur_logic::keybinds::recent_places` via [`note_place`], [`recent_places`] |
//! | `Onboarding.tsx`                      | [`open_onboarding`]          |
//! | `InterestsModal.tsx`                  | [`open_interests`]           |
//! | `interestsAsk.ts`                     | [`should_ask_interests`], [`maybe_ask_interests`] |
//! | `Settings.tsx` (the modal wrapper)    | [`open_settings`]            |

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ops::Range;
use std::rc::Rc;
use std::sync::Mutex;

use gpui::{
    AnyElement, App, AppContext, Context, Entity, FontWeight, InteractiveElement, IntoElement,
    ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Subscription,
    UniformListScrollHandle, Window, div, prelude::FluentBuilder, px, uniform_list,
};
use gpui_component::{
    Icon, WindowExt as _,
    input::{InputEvent, InputState, MoveDown, MoveUp},
    v_flex,
};
use gpui_kit_assets::IconName as L;
use zrzur_core::models as v0;
use zrzur_i18n::{t, t_ctx};
use zrzur_logic::common::username_rule::{self, UsernameProblem};
use zrzur_logic::keybinds::quick_switch::{
    RANK_LIMIT, SwitchItem, SwitchKind, rank_items, selected_id, with_folds,
};
use zrzur_logic::keybinds::recent_places::RecentPlaces;

use super::frame::{self, Action, ActionVariant, Frame, Size};
use super::kit;
use crate::state::{AppState, Route, SettingsTarget};
use crate::theme::Palette;
use crate::ui::frame::tok;
use crate::ui::settings::parts::hrow;
use crate::ui::{arg, colors, is_rtl, tf};

// ============================================================ quickSwitch

/// A place the switcher can open: the web's `Entry` (a `SwitchItem` of
/// `zrzur_logic::keybinds::quick_switch` and what it opens).
#[derive(Clone, Debug)]
pub struct Entry {
    pub item: SwitchItem,
    pub avatar: Option<String>,
    pub voice: bool,
    target: Target,
}

impl std::ops::Deref for Entry {
    type Target = SwitchItem;
    fn deref(&self) -> &SwitchItem {
        &self.item
    }
}

impl std::ops::DerefMut for Entry {
    fn deref_mut(&mut self) -> &mut SwitchItem {
        &mut self.item
    }
}

#[derive(Clone, Debug)]
enum Target {
    Channel { server: String, channel: String },
    Conversation(String),
    Server(String),
    Friend(String),
}

impl Entry {
    fn new(
        kind: SwitchKind,
        id: &str,
        name: String,
        place: Option<String>,
        target: Target,
    ) -> Self {
        let mut item = SwitchItem::new(kind, id, name);
        item.place = place;
        // `withFolds`: the name and the place folded once per list
        Self {
            item: with_folds(item),
            avatar: None,
            voice: false,
            target,
        }
    }
}

/// `rankItems` over the entries, as indices into them.
fn rank_entries(entries: &[Entry], query: &str, recents: &[String]) -> Vec<usize> {
    let at: HashMap<&str, usize> = entries
        .iter()
        .enumerate()
        .map(|(i, e)| (e.id.as_str(), i))
        .collect();
    rank_items(entries.iter().map(|e| &e.item), query, recents, RANK_LIMIT)
        .into_iter()
        .filter_map(|item| at.get(item.id.as_str()).copied())
        .collect()
}

// =========================================================== recentPlaces

/// Recent places of every account on this device: the web's `localStorage`
/// entries (`zrzur:recent-places:<user>`), kept in a file, read once.
static RECENTS: Mutex<Option<RecentPlaces>> = Mutex::new(None);

fn recents_file() -> std::path::PathBuf {
    crate::session::data_dir().join("recent-places.json")
}

fn with_recents<T>(f: impl FnOnce(&mut RecentPlaces) -> T) -> T {
    let mut guard = RECENTS.lock().unwrap_or_else(|e| e.into_inner());
    let places = guard.get_or_insert_with(|| {
        let entries: BTreeMap<String, String> = std::fs::read_to_string(recents_file())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        RecentPlaces::from_entries(entries)
    });
    f(places)
}

fn save_recents(places: &RecentPlaces) {
    // recent places are a convenience: a failed write is ignored
    if let Ok(json) = serde_json::to_string(places.entries()) {
        let _ = std::fs::write(recents_file(), json);
    }
}

/// The web address of a route (what `placeFromPath` reads).
pub fn route_path(route: &Route) -> Option<String> {
    match route {
        Route::Channel { server, channel } => Some(format!("/server/{server}/channel/{channel}")),
        Route::Conversation(channel) => Some(format!("/channel/{channel}")),
        Route::Server(server) => Some(format!("/server/{server}")),
        _ => None,
    }
}

/// `recentPlaces`: ids of places this account visited on this device, most
/// recent first.
pub fn recent_places(user: Option<&str>) -> Vec<String> {
    with_recents(|r| r.recent_places(user))
}

/// `notePlace`: remember a visit (call it on every navigation).
pub fn note_place(user: Option<&str>, route: &Route) {
    let Some(path) = route_path(route) else {
        return;
    };
    with_recents(|r| {
        if r.note_place(&path, user) {
            save_recents(r);
        }
    });
}

/// `forgetRecentPlaces`: signing out, every account's recent places go.
pub fn forget_recent_places() {
    with_recents(|r| r.forget_recent_places());
    let _ = std::fs::remove_file(recents_file());
}

// ========================================================= QuickSwitcher

/// A result row (48) and the list's gap (2)
const ROW: f32 = 50.;

/// Ctrl+K: jump to a channel, a conversation, a server or a friend by
/// name. Recent places first; ↑ ↓ choose, Enter opens, Esc closes. Like the
/// web's `search()`, nothing opens over another dialog.
pub fn open_quick_switcher(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
) -> Option<Entity<QuickSwitcher>> {
    if window.has_active_dialog(cx) {
        return None;
    }
    let view = cx.new(|cx| QuickSwitcher::new(state.clone(), window, cx));
    frame::open(window, cx, Size::Md, false, view.clone());
    view.read(cx)
        .query
        .clone()
        .update(cx, |s, cx| s.focus(window, cx));
    super::dev_view(cx, &view, QuickSwitcher::dev);
    Some(view)
}

pub struct QuickSwitcher {
    state: Entity<AppState>,
    query: Entity<InputState>,
    /// The list taken once when the window opened (names folded once): new
    /// messages arriving meanwhile don't rebuild it or move the choice.
    entries: Rc<Vec<Entry>>,
    recents: Vec<String>,
    results: Vec<usize>,
    chosen: Option<String>,
    scroll: UniformListScrollHandle,
    _subs: Vec<Subscription>,
}

/// `channelListed`: a server channel only when its server is known and you
/// may view it; direct messages only when open.
fn channel_listed(s: &AppState, channel: &v0::Channel) -> bool {
    match channel {
        v0::Channel::TextChannel { server, id, .. } => {
            s.store.servers.contains_key(server)
                && zrzur_core::permissions::can(
                    &s.store,
                    id,
                    zrzur_core::permissions::Permission::ViewChannel,
                )
        }
        v0::Channel::DirectMessage { active, .. } => *active,
        v0::Channel::Group { .. } | v0::Channel::SavedMessages { .. } => true,
    }
}

fn build_entries(s: &AppState) -> Vec<Entry> {
    use crate::ui::avatar::{file_url, user_avatar};
    let mut list = Vec::new();
    let mut with_conversation: HashSet<String> = HashSet::new();
    let me = s.store.me.clone();

    // the store is a map: a steady order for equal ranks
    let mut channels: Vec<&v0::Channel> = s.store.channels.values().collect();
    channels.sort_by(|a, b| a.id().cmp(b.id()));
    for channel in channels {
        if !channel_listed(s, channel) {
            continue;
        }
        let id = channel.id();
        let mut item = match channel {
            v0::Channel::TextChannel {
                server,
                name,
                voice,
                ..
            } => {
                let place = s.store.servers.get(server).map(|sv| sv.name.clone());
                let mut item = Entry::new(
                    SwitchKind::Channel,
                    id,
                    name.clone(),
                    place,
                    Target::Channel {
                        server: server.clone(),
                        channel: id.to_owned(),
                    },
                );
                item.voice = voice.is_some();
                item
            }
            v0::Channel::DirectMessage { .. } => {
                let partner = s.store.dm_partner(channel);
                if let Some(u) = partner {
                    with_conversation.insert(u.id.clone());
                }
                let mut item = Entry::new(
                    SwitchKind::Conversation,
                    id,
                    crate::ui::home::conversation_name(s, channel),
                    Some(t("Direct message").into_owned()),
                    Target::Conversation(id.to_owned()),
                );
                item.avatar = partner.and_then(|u| user_avatar(s, &u.id, None));
                item
            }
            v0::Channel::Group { name, icon, .. } => {
                let mut item = Entry::new(
                    SwitchKind::Conversation,
                    id,
                    name.clone(),
                    Some(t("Group").into_owned()),
                    Target::Conversation(id.to_owned()),
                );
                item.avatar = icon.as_ref().and_then(|f| file_url(s, f));
                item
            }
            v0::Channel::SavedMessages { .. } => {
                let mut item = Entry::new(
                    SwitchKind::Conversation,
                    id,
                    t("Saved notes").into_owned(),
                    Some(t("Only you").into_owned()),
                    Target::Conversation(id.to_owned()),
                );
                item.avatar = me.as_deref().and_then(|u| user_avatar(s, u, None));
                item
            }
        };
        item.unread = s.store.is_unread(id);
        item.mentions = s.store.mention_count(id) as u32;
        item.updated_at = zrzur_core::store::last_message_id(channel)
            .map(crate::ui::time::ulid_ms)
            .unwrap_or(0);
        list.push(item);
    }

    for server in s.store.ordered_servers() {
        let (unread, mentions) = s.store.server_unread(&server.id);
        let mut item = Entry::new(
            SwitchKind::Server,
            &server.id,
            server.name.clone(),
            Some(t("Server").into_owned()),
            Target::Server(server.id.clone()),
        );
        item.unread = unread;
        item.mentions = mentions as u32;
        item.avatar = server.icon.as_ref().and_then(|f| file_url(s, f));
        list.push(item);
    }

    // friends without an open conversation: choosing one opens it
    let mut friends: Vec<&v0::User> = s.store.friends();
    friends.sort_by(|a, b| a.id.cmp(&b.id));
    for user in friends {
        if with_conversation.contains(&user.id) {
            continue;
        }
        let name = user
            .display_name
            .clone()
            .unwrap_or_else(|| user.username.clone());
        let mut item = Entry::new(
            SwitchKind::Friend,
            &user.id,
            name,
            Some(t("Friend").into_owned()),
            Target::Friend(user.id.clone()),
        );
        item.avatar = user_avatar(s, &user.id, None);
        list.push(item);
    }
    list
}

impl QuickSwitcher {
    fn new(state: Entity<AppState>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (entries, recents) = {
            let s = state.read(cx);
            // the place on screen was visited (the web notes every navigation)
            note_place(s.store.me.as_deref(), &s.route);
            (build_entries(s), recent_places(s.store.me.as_deref()))
        };
        let query = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(t("Channels, conversations, servers and friends").into_owned())
        });
        let subs = vec![cx.subscribe_in(
            &query,
            window,
            |this: &mut Self, _, ev: &InputEvent, window, cx| match ev {
                InputEvent::Change => this.requery(cx),
                InputEvent::PressEnter { .. } => this.choose_selected(window, cx),
                _ => {}
            },
        )];
        let results = rank_entries(&entries, "", &recents);
        Self {
            state,
            query,
            entries: Rc::new(entries),
            recents,
            results,
            chosen: None,
            scroll: UniformListScrollHandle::new(),
            _subs: subs,
        }
    }

    /// Development commands: `type <text>`, `down`, `up`, `enter`.
    pub fn dev(&mut self, cmd: &str, arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            "type" => {
                self.query
                    .update(cx, |s, cx| s.set_value(arg.to_owned(), window, cx));
                self.requery(cx);
            }
            "down" => self.step(1, cx),
            "up" => self.step(-1, cx),
            "enter" => self.choose_selected(window, cx),
            _ => {}
        }
        cx.notify();
    }

    fn query_text(&self, cx: &App) -> String {
        self.query.read(cx).value().to_string()
    }

    fn requery(&mut self, cx: &mut Context<Self>) {
        let q = self.query_text(cx);
        self.results = rank_entries(&self.entries, &q, &self.recents);
        self.chosen = None;
        self.scroll.scroll_to_item(0, gpui::ScrollStrategy::Top);
        cx.notify();
    }

    fn result_ids(&self) -> Vec<&str> {
        self.results
            .iter()
            .map(|ix| self.entries[*ix].id.as_str())
            .collect()
    }

    /// The row Enter opens.
    fn selected(&self) -> Option<usize> {
        let ids = self.result_ids();
        let id = selected_id(&ids, self.chosen.as_deref(), 0)?;
        self.results
            .iter()
            .copied()
            .find(|ix| self.entries[*ix].id == id)
    }

    fn step(&mut self, step: i32, cx: &mut Context<Self>) {
        let current = self.selected().map(|ix| self.entries[ix].id.clone());
        let next = {
            let ids = self.result_ids();
            selected_id(&ids, current.as_deref(), step)
                .map(|id| (ids.iter().position(|x| *x == id.as_str()), id))
        };
        if let Some((pos, _)) = &next
            && let Some(pos) = pos
        {
            self.scroll
                .scroll_to_item(*pos, gpui::ScrollStrategy::Nearest);
        }
        self.chosen = next.map(|(_, id)| id);
        cx.notify();
    }

    fn choose_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(ix) = self.selected() {
            self.choose(ix, window, cx);
        }
    }

    fn choose(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(entry) = self.entries.get(ix).cloned() else {
            return;
        };
        // checked again: the list was taken when the window opened (the web
        // only tells screen readers "You can't open this channel any more.")
        if let Target::Channel { channel, .. } = &entry.target {
            let s = self.state.read(cx);
            let allowed = s
                .store
                .channels
                .get(channel)
                .is_some_and(|c| channel_listed(s, c));
            if !allowed {
                log::info!(
                    "quick switcher: {}",
                    t("You can't open this channel any more.")
                );
                return;
            }
        }
        window.close_dialog(cx);
        self.state.update(cx, |s, cx| match entry.target {
            Target::Channel { server, channel } => {
                s.navigate(Route::Channel { server, channel }, cx)
            }
            Target::Conversation(id) => s.navigate(Route::Conversation(id), cx),
            Target::Server(id) => s.open_server(&id, cx),
            Target::Friend(user) => s.open_dm(&user, cx),
        });
    }

    fn render_rows(
        &mut self,
        range: Range<usize>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let p = colors(cx);
        let rtl = is_rtl();
        let selected = self.selected();
        let mut rows = Vec::with_capacity(range.len());
        for pos in range {
            let Some(ix) = self.results.get(pos).copied() else {
                continue;
            };
            let entry = &self.entries[ix];
            let is_selected = Some(ix) == selected;
            let id = entry.id.clone();
            let icon_color = if is_selected {
                tok::accent()
            } else {
                tok::icon_muted()
            };
            let mark: AnyElement = match entry.kind {
                SwitchKind::Channel => div()
                    .flex_none()
                    .size(px(32.))
                    .flex()
                    .items_center()
                    .justify_center()
                    // bare glyph, no tile (Maher 2026-12-15)
                    .child(
                        crate::ui::frame::icon(
                            if entry.voice { "speaker-high" } else { "hash" },
                            20.,
                        )
                        .text_color(icon_color),
                    )
                    .into_any_element(),
                // a server keeps the rail's rounded square
                SwitchKind::Server => {
                    crate::ui::frame::square_avatar(entry.avatar.clone(), &entry.name, 32.)
                }
                _ => round_avatar(&p, entry.avatar.clone(), &entry.name, 32.),
            };
            let start_text = |d: gpui::Div| if rtl { d.text_right() } else { d };
            let text = v_flex()
                .flex_1()
                .min_w_0()
                .child(start_text(
                    div()
                        .w_full()
                        .truncate()
                        .text_size(px(14.))
                        .line_height(px(20.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(tok::fg_primary())
                        // (lane setx) dir="auto", "…" on the end side
                        .when(crate::ui::dir_text::has_arabic(&entry.name), |d| d.flex().when(rtl, |d| d.justify_end()))
                        .child(crate::ui::dir_text::auto_one(&entry.name)),
                ))
                .when_some(entry.place.clone().filter(|s| !s.is_empty()), |d, place| {
                    d.child(start_text(
                        div()
                            .w_full()
                            .truncate()
                            .text_size(px(12.))
                            .line_height(px(16.))
                            .text_color(tok::fg_muted())
                            .when(crate::ui::dir_text::has_arabic(&place), |d| d.flex().when(rtl, |d| d.justify_end()))
                            .child(crate::ui::dir_text::auto_one(&place)),
                    ))
                });
            let state_mark: Option<AnyElement> = if entry.mentions > 0 {
                Some(
                    div()
                        .flex_none()
                        .min_w(px(18.))
                        .h(px(18.))
                        .px(px(5.))
                        .rounded_full()
                        .bg(tok::mention_badge())
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(11.))
                        .line_height(px(11.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(gpui::white())
                        .child(entry.mentions.to_string())
                        .into_any_element(),
                )
            } else if entry.unread {
                Some(
                    div()
                        .flex_none()
                        .size(px(8.))
                        .rounded_full()
                        .bg(tok::fg_primary())
                        .into_any_element(),
                )
            } else {
                None
            };
            // ↵ at the end of the row Enter opens
            let enter = is_selected.then(|| {
                div()
                    .flex_none()
                    .size(px(22.))
                    .rounded(px(5.))
                    .bg(tok::bg_raised())
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(12.))
                    .text_color(tok::fg_secondary())
                    .child("\u{21B5}")
            });
            // the row Enter opens: a soft fill and a short accent bar at its start
            let bar = is_selected.then(|| {
                let bar = div()
                    .absolute()
                    .top(px(10.))
                    .bottom(px(10.))
                    .w(px(3.))
                    .bg(tok::accent());
                if rtl {
                    bar.right_0().rounded_l(px(3.))
                } else {
                    bar.left_0().rounded_r(px(3.))
                }
            });
            let hover = tok::nav_hover();
            let hover_id = id.clone();
            rows.push(
                div()
                    .h(px(ROW))
                    .pb(px(2.))
                    .child(
                        hrow()
                            .id(SharedString::from(format!("switch-{id}")))
                            .relative()
                            .h(px(48.))
                            .gap(px(12.))
                            .py(px(6.))
                            .px(px(12.))
                            .rounded(px(8.))
                            .cursor_pointer()
                            .text_color(p.fg_primary)
                            .when(is_selected, |d| d.bg(tok::nav_selected()))
                            .when(!is_selected, move |d| d.hover(move |d| d.bg(hover)))
                            .on_mouse_move(cx.listener(move |this, _, _, cx| {
                                if this.chosen.as_deref() != Some(hover_id.as_str()) {
                                    this.chosen = Some(hover_id.clone());
                                    cx.notify();
                                }
                            }))
                            .on_click(
                                cx.listener(move |this, _, window, cx| this.choose(ix, window, cx)),
                            )
                            .children(bar)
                            .child(mark)
                            .child(text)
                            .children(state_mark)
                            .children(enter),
                    )
                    .into_any_element(),
            );
        }
        rows
    }
}

/// `Avatar shape="circle"`: the picture, else the name's initials.
fn round_avatar(p: &Palette, url: Option<String>, name: &str, size: f32) -> AnyElement {
    if url.is_some() {
        return crate::ui::avatar::avatar(url, size, p, None);
    }
    div()
        .flex_none()
        .size(px(size))
        .rounded_full()
        .bg(tok::bg_sidebar())
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(12. * size / 32.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(tok::fg_primary())
        .child(crate::ui::dir_text::auto_line(crate::ui::avatar::initials(name)))
        .into_any_element()
}

/// One key of the footer (`kbd`).
fn kbd(key: &str) -> gpui::Div {
    div()
        .min_w(px(20.))
        .h(px(20.))
        .px(px(5.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(5.))
        .text_size(px(11.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(tok::fg_secondary())
        .bg(tok::bg_raised())
        .child(key.to_owned())
}

impl Render for QuickSwitcher {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let searching = !self.query_text(cx).trim().is_empty();
        let heading = if searching {
            t("Results")
        } else {
            t("Recent and unread places")
        };
        let count = self.results.len();
        let search = kit::field("quick-switcher-search", &self.query)
            .prefix(
                Icon::new(L::Search)
                    .size(px(18.))
                    .text_color(tok::fg_muted()),
            )
            .render(window, cx);
        let list: AnyElement = if count == 0 {
            div()
                .p(px(12.))
                .text_size(px(14.))
                .text_color(tok::fg_muted())
                .when(is_rtl(), |d| d.text_right())
                .child(t("Nothing found. Try another name.").into_owned())
                .into_any_element()
        } else {
            uniform_list("switch-results", count, cx.processor(|this, range, window, cx| {
                // rows' pictures in the app's bounded cache (image_cache.rs)
                let rows = this.render_rows(range, window, cx);
                crate::image_cache::held_rows(rows, cx)
            }))
                .track_scroll(&self.scroll)
                .size_full()
                .into_any_element()
        };
        let key_group = |keys: &[&str], label: String| {
            hrow()
                .items_center()
                .gap(px(4.))
                .children(keys.iter().map(|k| kbd(k)))
                .child(label)
        };
        Frame::new("quick-switcher")
            .title(t("Go to").into_owned())
            .description(
                t("Start with # for channels, @ for people or * for servers.").into_owned(),
            )
            .child(
                v_flex()
                    .id("quick-switcher-fields")
                    .w_full()
                    .min_w_0()
                    .gap(px(12.))
                    .capture_action(cx.listener(|this, _: &MoveDown, _, cx| {
                        this.step(1, cx);
                        cx.stop_propagation();
                    }))
                    .capture_action(cx.listener(|this, _: &MoveUp, _, cx| {
                        this.step(-1, cx);
                        cx.stop_propagation();
                    }))
                    .child(search)
                    .child(
                        div()
                            .mt(px(4.))
                            .mb(px(-6.))
                            .px(px(4.))
                            .text_size(px(11.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(tok::fg_muted())
                            .when(is_rtl(), |d| d.text_right())
                            .child(heading.to_uppercase()),
                    )
                    .child(
                        div()
                            .h(px(348.))
                            .min_w_0()
                            .mx(px(-8.))
                            .px(px(8.))
                            .child(list),
                    )
                    .child(
                        hrow()
                            .flex_wrap()
                            .items_center()
                            .gap(px(16.))
                            .pt(px(12.))
                            .mt(px(-4.))
                            .border_t_1()
                            .border_color(tok::border_subtle())
                            .text_size(px(12.))
                            .text_color(tok::fg_muted())
                            .child(key_group(
                                &["\u{2191}", "\u{2193}"],
                                t_ctx("quick switcher", "Choose").into_owned(),
                            ))
                            .child(key_group(
                                &["\u{21B5}"],
                                t_ctx("quick switcher", "Open").into_owned(),
                            ))
                            .child(key_group(
                                &["Esc"],
                                t_ctx("quick switcher", "Close").into_owned(),
                            )),
                    ),
            )
    }
}

// ============================================================= Onboarding

/// What happens after the name was taken (the web's `callback`, which logs
/// in after success).
pub type OnboardingDone = Rc<dyn Fn(&mut Window, &mut App)>;

/// `usernameProblem` (`zrzur_logic::common::username_rule`, the server's
/// rule) in words: the onboarding and the edit-username dialog both use it.
pub(crate) fn username_problem(value: &str) -> Option<String> {
    Some(
        match username_rule::username_problem(value)? {
            UsernameProblem::Characters => {
                t("Use Latin letters (a-z), numbers, underscores (_) or dots (.).")
            }
            UsernameProblem::Dots => t("No two dots in a row."),
            UsernameProblem::Short => t("Use at least 2 characters."),
            UsernameProblem::Long => t("Use at most 32 characters."),
            UsernameProblem::Reserved => t("This username is reserved. Choose another one."),
        }
        .into_owned(),
    )
}

const USERNAME_MAX: usize = username_rule::USERNAME_MAX;

/// "Choose username": the name a new account picks (`POST /onboard/complete`).
pub fn open_onboarding(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    on_done: Option<OnboardingDone>,
) -> Entity<Onboarding> {
    let view = cx.new(|cx| Onboarding::new(state.clone(), on_done, window, cx));
    frame::open(window, cx, Size::Md, false, view.clone());
    view.read(cx)
        .username
        .clone()
        .update(cx, |s, cx| s.focus(window, cx));
    super::dev_view(cx, &view, Onboarding::dev);
    view
}

pub struct Onboarding {
    state: Entity<AppState>,
    username: Entity<InputState>,
    pending: bool,
    on_done: Option<OnboardingDone>,
    _subs: Vec<Subscription>,
}

impl Onboarding {
    fn new(
        state: Entity<AppState>,
        on_done: Option<OnboardingDone>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let username = cx.new(|cx| InputState::new(window, cx));
        let subs = vec![cx.subscribe_in(
            &username,
            window,
            |this: &mut Self, input, ev: &InputEvent, window, cx| match ev {
                InputEvent::Change => {
                    // maxlength 32
                    let value = input.read(cx).value().to_string();
                    if value.chars().count() > USERNAME_MAX {
                        let cut: String = value.chars().take(USERNAME_MAX).collect();
                        input.update(cx, |s, cx| s.set_value(cut, window, cx));
                    }
                    cx.notify();
                }
                InputEvent::PressEnter { .. } => this.submit(window, cx),
                _ => {}
            },
        )];
        Self {
            state,
            username,
            pending: false,
            on_done,
            _subs: subs,
        }
    }

    /// Development commands: `type <name>`, `ok`.
    pub fn dev(&mut self, cmd: &str, arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            "type" => self
                .username
                .update(cx, |s, cx| s.set_value(arg.to_owned(), window, cx)),
            "ok" => self.submit(window, cx),
            _ => {}
        }
        cx.notify();
    }

    fn value(&self, cx: &App) -> String {
        self.username.read(cx).value().to_string()
    }

    fn problem(&self, cx: &App) -> Option<String> {
        let v = self.value(cx);
        let v = v.trim();
        if v.is_empty() {
            None
        } else {
            username_problem(v)
        }
    }

    /// `Form2.canSubmit`: required, 2..=32, not sending.
    fn can_submit(&self, cx: &App) -> bool {
        let n = self.value(cx).chars().count();
        !self.pending && (2..=USERNAME_MAX).contains(&n)
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.problem(cx).is_some() || !self.can_submit(cx) {
            return;
        }
        let name = self.value(cx);
        self.pending = true;
        cx.notify();
        super::call(
            &self.state,
            window,
            cx,
            move |api| async move { api.onboard_complete(&name).await },
            |this: &mut Self, r, window, cx| {
                this.pending = false;
                match r {
                    Ok(user) => {
                        this.state.update(cx, |s, cx| {
                            s.store.upsert_user(user);
                            cx.notify();
                        });
                        window.close_dialog(cx);
                        if let Some(done) = this.on_done.clone() {
                            done(window, cx);
                        }
                    }
                    // the web's `showError`
                    Err(e) => this.state.update(cx, |s, cx| s.show_error(e, cx)),
                }
                cx.notify();
            },
        );
    }
}

impl Render for Onboarding {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let problem = self.problem(cx);
        let can = self.can_submit(cx) && problem.is_none();
        let view = cx.entity().downgrade();
        let field = kit::field("onboarding-username", &self.username)
            .ltr()
            .label(t("Username").into_owned())
            .counter(USERNAME_MAX)
            .disabled(self.pending)
            .invalid(problem.is_some())
            .render(window, cx);
        // the field's error replaces its helper line
        let below = match &problem {
            Some(e) => div()
                .text_size(px(12.))
                .line_height(px(16.))
                .text_color(p.error)
                .child(crate::ui::dir_text::says(e.clone())),
            None => div()
                .text_size(px(12.))
                .line_height(px(16.))
                .text_color(p.fg_muted)
                .child(crate::ui::dir_text::says(t("Latin letters, numbers, _ and . (2 to 32)."))),
        };
        let below = if is_rtl() { below.text_right() } else { below };
        Frame::new("onboarding")
            .title(t("Choose username").into_owned())
            .disabled(self.pending)
            .action(Action::cancel())
            .action(
                Action::new(t("Good").into_owned())
                    .disabled(!can)
                    .loading(self.pending)
                    .on_click(move |window, cx| {
                        if let Some(v) = view.upgrade() {
                            v.update(cx, |this, cx| this.submit(window, cx));
                        }
                    }),
            )
            .child(frame::column().child(v_flex().w_full().gap(px(8.)).child(field).child(below)))
    }
}

// ============================================================== Interests

/// `shouldAskInterests`: the server asks role questions, the member holds
/// none of the roles they give, and the window was not skipped or finished
/// on this device yet.
pub fn should_ask_interests(
    questions: &[v0::LobbyRoleQuestion],
    member_roles: &[String],
    dismissed: bool,
) -> bool {
    if dismissed {
        return false;
    }
    let roles: Vec<&str> = questions
        .iter()
        .flat_map(|q| q.options.iter().map(|o| o.role.as_str()))
        .collect();
    if roles.is_empty() {
        return false;
    }
    !roles.iter().any(|r| member_roles.iter().any(|m| m == r))
}

/// `interestsKey`: the window was skipped or finished for this server.
pub fn interests_key(server: &str, user: &str) -> String {
    format!("zrzur:interests:{server}:{user}")
}

fn interests_file() -> std::path::PathBuf {
    crate::session::data_dir().join("interests-asked.json")
}

/// The keys of the file, read once (perf: it was read from the disk on every
/// frame of every server page); [`dismiss_interests`] keeps both the same.
static DISMISSED: Mutex<Option<Vec<String>>> = Mutex::new(None);

fn dismissed_keys() -> Vec<String> {
    DISMISSED
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_with(|| {
            std::fs::read_to_string(interests_file())
                .ok()
                .and_then(|s| serde_json::from_str(&s).ok())
                .unwrap_or_default()
        })
        .clone()
}

/// Whether the window was skipped or finished for this server on this device.
pub fn interests_dismissed(server: &str, user: &str) -> bool {
    dismissed_keys().contains(&interests_key(server, user))
}

fn dismiss_interests(server: &str, user: &str) {
    let mut list = dismissed_keys();
    let key = interests_key(server, user);
    if !list.contains(&key) {
        list.push(key);
        // storage blocked: the window may simply ask again next time
        if let Ok(json) = serde_json::to_string(&list) {
            let _ = std::fs::write(interests_file(), json);
        }
        *DISMISSED.lock().unwrap_or_else(|e| e.into_inner()) = Some(list);
    }
}

/// Servers asked in this run (the web's `askedInterests`).
static ASKED: Mutex<Option<HashSet<String>>> = Mutex::new(None);

/// The server sidebar's first-visit check (`ServerSidebar.tsx`): asks the
/// role questions once, before anything else. Call it when a server's
/// sidebar shows and when the member's roles change; true when it opened.
pub fn maybe_ask_interests(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    server: &str,
) -> bool {
    let asked = ASKED
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .is_some_and(|a| a.contains(server));
    if asked {
        return false;
    }
    let ask = {
        let s = state.read(cx);
        let Some(me) = s.store.me.clone() else {
            return false;
        };
        let Some(member) = s.store.member(server, &me) else {
            return false;
        };
        let questions = s
            .store
            .servers
            .get(server)
            .and_then(|sv| sv.lobby.as_ref())
            .map(|l| l.onboarding.as_slice())
            .unwrap_or(&[]);
        should_ask_interests(questions, &member.roles, interests_dismissed(server, &me))
    };
    if !ask || window.has_active_dialog(cx) {
        return false;
    }
    ASKED
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_with(HashSet::new)
        .insert(server.to_owned());
    open_interests(window, cx, state, server);
    true
}

/// Roles by interest: asked when someone first opens a server, and from the
/// server menu any time after. Picking an answer gives its role at once;
/// picking it again takes it back. Skip or Done: not asked again here.
pub fn open_interests(
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    server: &str,
) -> Entity<Interests> {
    let view = cx.new(|cx| Interests::new(state.clone(), server.to_owned(), cx));
    frame::open(window, cx, Size::Md, false, view.clone());
    super::dev_view(cx, &view, Interests::dev);
    view
}

pub struct Interests {
    state: Entity<AppState>,
    server: String,
    user: Option<String>,
    /// The option being sent
    answering: Option<String>,
    error: Option<String>,
}

impl Interests {
    fn new(state: Entity<AppState>, server: String, cx: &mut Context<Self>) -> Self {
        let user = state.read(cx).store.me.clone();
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        Self {
            state,
            server,
            user,
            answering: None,
            error: None,
        }
    }

    /// Development commands: `pick <question> <option>` (indices from 0).
    pub fn dev(&mut self, cmd: &str, arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        if cmd != "pick" {
            return;
        }
        let mut it = arg
            .split_whitespace()
            .filter_map(|n| n.parse::<usize>().ok());
        let (Some(qi), Some(oi)) = (it.next(), it.next()) else {
            return;
        };
        let found = {
            let s = self.state.read(cx);
            s.store
                .servers
                .get(&self.server)
                .and_then(|sv| sv.lobby.as_ref())
                .and_then(|l| l.onboarding.get(qi))
                .and_then(|q| {
                    q.options
                        .get(oi)
                        .map(|o| (q.id.clone(), o.id.clone(), o.role.clone()))
                })
        };
        if let Some((q, o, role)) = found {
            let chosen = self.has_role(&role, cx);
            self.answer(q, o, chosen, window, cx);
        }
    }

    fn has_role(&self, role: &str, cx: &App) -> bool {
        let s = self.state.read(cx);
        self.user
            .as_deref()
            .and_then(|me| s.store.member(&self.server, me))
            .is_some_and(|m| m.roles.iter().any(|r| r == role))
    }

    fn answer(
        &mut self,
        question: String,
        option: String,
        chosen: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.answering.is_some() {
            return;
        }
        self.answering = Some(option.clone());
        self.error = None;
        cx.notify();
        let server = self.server.clone();
        super::call(
            &self.state,
            window,
            cx,
            move |api| async move {
                if chosen {
                    api.remove_lobby_answer(&server, &question, &option).await
                } else {
                    api.answer_lobby_question(&server, &question, &option).await
                }
            },
            |this: &mut Self, r, _, cx| {
                this.answering = None;
                match r {
                    // the member with its new roles (ServerMemberUpdate follows)
                    Ok(member) => {
                        let key = (this.server.clone(), member.id.user.clone());
                        this.state.update(cx, |s, cx| {
                            s.store.members.insert(key, member);
                            cx.notify();
                        });
                    }
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }
}

impl Drop for Interests {
    // whatever closes the window (Skip, Done, Esc, outside), it was answered
    fn drop(&mut self) {
        if let Some(user) = &self.user {
            dismiss_interests(&self.server, user);
        }
    }
}

/// `RoleChoices`: `repeat(auto-fill, minmax(168px, 1fr))` in the md dialog
/// (400 inside) makes two columns.
const CHOICE_COLUMNS: usize = 2;

impl Render for Interests {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let rtl = is_rtl();
        let (name, questions, roles) = {
            let s = self.state.read(cx);
            match s.store.servers.get(&self.server) {
                Some(sv) => (
                    sv.name.clone(),
                    sv.lobby
                        .as_ref()
                        .map(|l| l.onboarding.clone())
                        .unwrap_or_default(),
                    sv.roles.clone(),
                ),
                None => (String::new(), Vec::new(), Default::default()),
            }
        };
        let busy = self.answering.is_some();
        let pick = tok::accent();
        let start_text = move |d: gpui::Div| if rtl { d.text_right() } else { d };

        let mut body = v_flex().w_full().gap(px(15.)).child(start_text(frame::text(
            t("Pick what interests you. You get each role right away and can change it any time from the server menu.")
                .into_owned(),
        )));
        for (qi, question) in questions.iter().enumerate() {
            let mut choices: Vec<AnyElement> = Vec::new();
            for (oi, option) in question.options.iter().enumerate() {
                // an answer whose role was deleted is not offered
                let Some(role) = roles.get(&option.role) else {
                    continue;
                };
                let assigned = self.has_role(&option.role, cx);
                let sending = self.answering.as_deref() == Some(option.id.as_str());
                let swatch = role
                    .colour
                    .as_deref()
                    .and_then(crate::ui::chat::css_colour)
                    .unwrap_or(tok::fg_muted());
                let tooltip: SharedString = if assigned {
                    t("You have this role. Choose again to remove it.")
                        .into_owned()
                        .into()
                } else {
                    tf("Get the {0} role", &[arg(role.name.clone())]).into()
                };
                let (q_id, o_id) = (question.id.clone(), option.id.clone());
                let hover_bg = frame::float_hover();
                let hover_border = pick.opacity(0.4);
                let state_icon = if sending {
                    L::Hourglass
                } else if assigned {
                    L::Check
                } else {
                    L::Plus
                };
                let choice = hrow()
                    .id(SharedString::from(format!("interest-{qi}-{oi}")))
                    .flex_1()
                    .min_w_0()
                    .min_h(px(48.))
                    .px(px(12.))
                    .gap(px(12.))
                    .items_center()
                    .rounded(px(frame::BOX_RADIUS))
                    .border_1()
                    .border_color(if assigned {
                        pick.opacity(0.75)
                    } else {
                        frame::box_border()
                    })
                    .bg(if assigned {
                        crate::ui::frame::mix(pick, frame::card(), 0.07)
                    } else {
                        frame::box_bg()
                    })
                    .text_size(px(14.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(tok::fg_primary())
                    .when(busy && !assigned, |d| d.opacity(0.6))
                    .when(!busy, move |d| {
                        d.cursor_pointer()
                            .hover(move |d| d.bg(hover_bg).border_color(hover_border))
                    })
                    .tooltip(crate::ui::kit::tooltip::tooltip(tooltip.clone()))
                    .when(!busy, |d| {
                        d.on_click(cx.listener(move |this, _, window, cx| {
                            this.answer(q_id.clone(), o_id.clone(), assigned, window, cx)
                        }))
                    })
                    .child(
                        div()
                            .flex_none()
                            .size(px(12.))
                            .rounded_full()
                            .bg(swatch)
                            .border(px(3.))
                            .border_color(tok::fg_primary().opacity(0.06)),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(2.))
                            .py(px(8.))
                            .child(start_text(
                                div().w_full().truncate().child(crate::ui::dir_text::auto_line(&option.label)),
                            ))
                            // which role this gives, when the answer says otherwise
                            .when(role.name != option.label, |d| {
                                d.child(start_text(
                                    div()
                                        .w_full()
                                        .truncate()
                                        .text_size(px(12.))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(tok::fg_muted())
                                        .child(crate::ui::dir_text::says_line(tf("Role: {0}", &[arg(role.name.clone())]))),
                                ))
                            }),
                    )
                    .child(
                        div()
                            .flex_none()
                            .size(px(22.))
                            .rounded_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .border(px(1.5))
                            .border_color(if assigned {
                                pick
                            } else {
                                tok::fg_primary().opacity(0.28)
                            })
                            .when(assigned, |d| d.bg(pick))
                            .text_color(if assigned {
                                gpui::white()
                            } else {
                                tok::fg_secondary()
                            })
                            .child(Icon::new(state_icon).size(px(14.))),
                    );
                choices.push(choice.into_any_element());
            }
            let mut grid = v_flex().w_full().gap(px(8.));
            let mut it = choices.into_iter().peekable();
            while it.peek().is_some() {
                let mut row = hrow().w_full().gap(px(8.));
                for _ in 0..CHOICE_COLUMNS {
                    row = match it.next() {
                        Some(c) => row.child(c),
                        None => row.child(div().flex_1()),
                    };
                }
                grid = grid.child(row);
            }
            body = body.child(
                v_flex()
                    .w_full()
                    .gap(px(8.))
                    .child(start_text(
                        div()
                            .text_size(px(15.))
                            .line_height(px(22.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(tok::fg_primary())
                            .child(question.question.clone()),
                    ))
                    .when_some(
                        question.description.clone().filter(|d| !d.is_empty()),
                        |d, desc| {
                            d.child(start_text(
                                div()
                                    .text_size(px(13.))
                                    .text_color(tok::fg_secondary())
                                    .child(desc),
                            ))
                        },
                    )
                    .child(grid),
            );
        }
        if let Some(e) = self.error.clone() {
            body = body.child(start_text(
                div().text_size(px(13.)).text_color(p.danger).child(e),
            ));
        }

        Frame::new("interests")
            .title(tf(
                "Welcome to {0}",
                &[arg(format!("\u{2068}{name}\u{2069}"))],
            ))
            .action(Action::new(t("Skip").into_owned()).variant(ActionVariant::Text))
            .action(Action::new(t("Done").into_owned()).variant(ActionVariant::Primary))
            .child(body)
    }
}

// =============================================================== Settings

/// Which settings the modal shows (the web's `SettingsConfigurations`
/// keys: `user`, `server`, `channel`, `category`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SettingsConfig {
    User,
    Server(String),
    Channel(String),
    Category { server: String, category: String },
}

/// `Settings.tsx`: settings over the whole window, below the title bar
/// (which stays in reach); Escape closes them. The native app draws them
/// from `AppState::settings` in `ui/mod.rs` (the layer and the frame); this
/// opens them at `initial_page` (else the first page). False for the
/// configurations the native settings do not have yet (channel, category).
pub fn open_settings(
    _window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
    config: SettingsConfig,
    initial_page: Option<String>,
) -> bool {
    let target = match config {
        SettingsConfig::User => {
            SettingsTarget::User(initial_page.unwrap_or_else(|| "account".to_owned()))
        }
        SettingsConfig::Server(server) => SettingsTarget::Server {
            server,
            page: initial_page.unwrap_or_else(|| "overview".to_owned()),
        },
        SettingsConfig::Channel(_) | SettingsConfig::Category { .. } => {
            log::warn!("settings: channel and category settings are not in the native app yet");
            return false;
        }
    };
    state.update(cx, |s, cx| s.open_settings(target, cx));
    true
}

// ============================================================ dev command

/// Development command `modal <name> [args]` for the dialogs in this file;
/// false when the name is not one of them. `@` is the server on screen.
/// - `quick-switcher`
/// - `onboarding`
/// - `interests [server|@]`
/// - `settings [page]` (user), `settings server <server|@> [page]`
pub fn dev_open(
    name: &str,
    args: &[&str],
    window: &mut Window,
    cx: &mut App,
    state: &Entity<AppState>,
) -> bool {
    let resolve = |a: &str, cx: &App| -> String {
        let s = state.read(cx);
        match a {
            "@" => s.current_server().unwrap_or_default().to_owned(),
            "." => s.current_channel().unwrap_or_default(),
            other => other.to_owned(),
        }
    };
    match name {
        "quick-switcher" => {
            open_quick_switcher(window, cx, state);
        }
        "onboarding" => {
            open_onboarding(window, cx, state, None);
        }
        "interests" => {
            let server = resolve(args.first().copied().unwrap_or("@"), cx);
            if !server.is_empty() {
                open_interests(window, cx, state, &server);
            }
        }
        "settings" => {
            let (config, page) = match args {
                ["server", server, rest @ ..] => (
                    SettingsConfig::Server(resolve(server, cx)),
                    rest.first().map(|p| (*p).to_owned()),
                ),
                [page, ..] => (SettingsConfig::User, Some((*page).to_owned())),
                [] => (SettingsConfig::User, None),
            };
            open_settings(window, cx, state, config, page);
        }
        _ => return false,
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn routes_are_places() {
        let c = "01HZZZZZZZZZZZZZZZZZZZZZZZ".to_owned();
        let path = route_path(&Route::Conversation(c.clone())).unwrap();
        assert_eq!(
            zrzur_logic::keybinds::recent_places::place_from_path(&path),
            Some(c.as_str())
        );
        assert_eq!(route_path(&Route::Friends), None);
    }

    #[test]
    fn ranks_entries_by_index() {
        let e = |id: &str, name: &str| {
            Entry::new(
                SwitchKind::Server,
                id,
                name.into(),
                None,
                Target::Server(id.into()),
            )
        };
        let entries = vec![e("a", "random"), e("b", "general")];
        assert_eq!(rank_entries(&entries, "gen", &[]), vec![1]);
    }

    #[test]
    fn usernames() {
        assert!(username_problem("ab").is_none());
        assert!(username_problem("a").is_some());
        assert!(username_problem("a..b").is_some());
        assert!(username_problem("أحمد").is_some());
        assert!(username_problem("zrzur").is_some());
        assert!(username_problem(&"a".repeat(33)).is_some());
    }
}

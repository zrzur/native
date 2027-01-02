//! Settings over the whole window, ported from the web's
//! `app/interface/settings`:
//!
//! | web                                   | here                                  |
//! |---------------------------------------|---------------------------------------|
//! | `Settings.tsx` (frame)                | [`SettingsView`]                      |
//! | `_layout/Sidebar.tsx` `SettingsSidebar` | [`SettingsView::sidebar`]           |
//! | `_layout/SidebarButton.tsx`           | [`sidebar_button`]                    |
//! | `_layout/Content.tsx` `SettingsContent` | [`SettingsView::content`]           |
//! | `user/_AccountCard.tsx` `AccountCard` | [`account_card`]                      |
//! | `server/ServerCard.tsx`               | [`server_card`]                       |
//! | `UserSettings.tsx` (list, tabs)       | [`user_groups`], [`user_tabs`]        |
//! | `ServerSettings.tsx` (list)           | [`server::groups`]                    |
//! | `SettingsTabs.tsx`                    | [`parts::text_tabs`] + [`SettingsView`] |

pub mod account;
// lane passkey: the Passkeys rows of Security
pub mod appearance;
pub mod passkeys;
// lane motion: AnimationSettings.tsx "Animations" section (wire into appearance)
pub mod animations;
// lane motion: the per-part editor under the Animations switches
pub mod animation_areas;
pub mod blocked;
// lane plus: Your subscriptions (registered in `page()` by the settings lane)
pub mod plus;
pub mod plus_history;
pub mod plus_page;
pub use zrzur_ui_settings::parts; // (K38 split) in crates/zrzur-ui-settings
pub mod language;
pub mod native;
pub mod notifications;
pub mod pages;
pub mod privacy;
pub mod profile;
pub mod profile_extras;
pub mod profile_look;
pub mod server;
pub mod server_profiles;
pub mod server_tag_wear;
pub mod sessions;
// (lane e2ee) Settings › Encryption (0023)
pub mod encryption;
// lane setx
pub mod account_notices;
pub mod activity;
pub mod bug_report;
pub mod connected_apps;
pub mod connections;
pub mod event_notices;
pub mod my_badges;
pub mod programs;
pub mod reports;
pub mod screen_layout;
pub mod setx_kit;
mod streaming;
pub mod voice_camera;
pub mod voice_keys;
pub mod voice_live;
pub mod voice_prefs;
pub mod voice_screen;
pub mod voice_sensitivity;
mod voice_switch_rows;
// (K38 split) in crates/zrzur-ui-settings
pub mod birth_month;
// (K38 split) in crates/zrzur-ui-settings
pub mod setx_dev;
pub mod voice_ptt;
pub use zrzur_ui_settings::leave_guard; // (K38 split) in crates/zrzur-ui-settings
// lane routes
pub mod support;

use std::collections::HashMap;

use gpui::{
    AnyView, AppContext, BoxShadow, Context, Entity, FocusHandle, Focusable, FontWeight,
    InteractiveElement, IntoElement, KeyBinding, ParentElement, Render, SharedString,
    StatefulInteractiveElement, Styled, Window, actions, div, point, prelude::FluentBuilder, px,
};
use gpui_component::{Icon, v_flex};
use gpui_kit_assets::IconName as L;
use zrzur_i18n::{t, t_ctx};

use super::colors;
use crate::state::{AppState, SettingsTarget, StateEvent};
use crate::theme::Palette;
use crate::ui::avatar::{avatar_on, presence_of, user_avatar};
use crate::ui::is_rtl;
use parts::{hrow, text};

actions!(settings, [CloseSettings]);

pub fn init(cx: &mut gpui::App) {
    cx.bind_keys([KeyBinding::new("escape", CloseSettings, Some("Settings"))]);
}

/// One entry in the sidebar: its page id, the tabs it holds (`pages`),
/// icon, title and the page's one-line description (server pages).
pub struct Entry {
    pub id: &'static str,
    pub pages: &'static [&'static str],
    pub icon: L,
    pub label: String,
    pub description: Option<String>,
    pub danger: bool,
}

/// A sidebar category: title (may be empty) and entries.
pub struct Group {
    pub title: String,
    pub entries: Vec<Entry>,
}

fn entry(
    id: &'static str,
    pages: &'static [&'static str],
    icon: L,
    label: impl Into<String>,
) -> Entry {
    Entry {
        id,
        pages,
        icon,
        label: label.into(),
        description: None,
        danger: false,
    }
}

/// `UserSettings.tsx` `list()`: the categories in the web's order. Billing,
/// Trust & Safety and the admin panel stay hidden as on the web for this
/// account (no Feather offer, no staff tools).
fn user_groups() -> Vec<Group> {
    vec![
        Group {
            title: t("User settings").into_owned(),
            entries: vec![
                entry(
                    "account",
                    &["sessions", "encryption"],
                    L::UserCog,
                    t("My account"),
                ),
                entry(
                    "profile",
                    &["server-profiles", "badges", "stickers"],
                    L::UserPen,
                    t("Profile"),
                ),
                entry(
                    "privacy",
                    &["ignored", "blocked", "my-data"],
                    L::Lock,
                    t("Privacy & safety"),
                ),
                entry(
                    "connections",
                    &["activity", "connected-apps"],
                    L::Link,
                    t("Connections"),
                ),
            ],
        },
        Group {
            title: t("Look & language").into_owned(),
            entries: vec![
                entry("appearance", &[], L::Palette, t("Appearance")),
                entry("accessibility", &[], L::PersonStanding, t("Accessibility")),
                entry("language", &[], L::Languages, t("Language")),
            ],
        },
        Group {
            title: t("Calls & notifications").into_owned(),
            entries: vec![
                entry(
                    "voice",
                    &["camera", "screen", "game-keys"],
                    L::Mic,
                    t("Voice & Video"),
                ),
                entry("notifications", &["sounds"], L::Bell, t("Notifications")),
            ],
        },
        Group {
            title: t("This device").into_owned(),
            entries: vec![
                entry("keybinds", &[], L::Keyboard, t("Keyboard shortcuts")),
                entry("data", &[], L::CloudDownload, t("Save data")),
                // `native` (Native.tsx): the desktop app's own settings
                entry("native", &[], L::Monitor, t("Desktop")),
                // the overlay over games (Windows)
                entry("overlay", &[], L::Gamepad2, t("Game overlay")),
                entry("streaming", &[], L::EyeOff, t("Streamer mode")),
                // (lane tall) the tall screen, where people look for it
                entry("screen-layout", &[], L::Smartphone, t("Screen layout")),
                entry("advanced", &[], L::FlaskConical, t("Advanced")),
            ],
        },
        Group {
            title: t("Help").into_owned(),
            entries: vec![
                entry("support", &[], L::Headset, t("Contact support")),
                entry(
                    "feedback",
                    &["reports"],
                    L::MessageSquareText,
                    t("Feedback & reports"),
                ),
                entry("whats-new", &[], L::Megaphone, t("What's New")),
            ],
        },
        Group {
            title: t("Developers").into_owned(),
            entries: vec![entry("developers", &[], L::Code, t("Developer Portal"))],
        },
        Group {
            title: String::new(),
            entries: vec![Entry {
                danger: true,
                ..entry("logout", &[], L::LogOut, t("Log out"))
            }],
        },
    ]
}

/// `UserSettings.tsx` `render()`: the pages shown as tabs of one entry.
fn user_tabs(entry: &str) -> Vec<(&'static str, String)> {
    match entry {
        "account" => vec![
            ("account", t("Account").into()),
            ("sessions", t("Devices").into()),
            ("encryption", t("Encryption").into()),
        ],
        "profile" => vec![
            ("profile", t("Edit profile").into()),
            ("server-profiles", t("Server profiles").into()),
            ("badges", t("Badges").into()),
            ("stickers", t("My stickers").into()),
        ],
        "privacy" => vec![
            ("privacy", t("Privacy").into()),
            ("ignored", t("Ignored").into()),
            ("blocked", t("Blocked").into()),
            ("my-data", t("My data").into()),
        ],
        "connections" => vec![
            ("connections", t("Accounts").into()),
            ("activity", t("Activity").into()),
            ("connected-apps", t("Connected apps").into()),
        ],
        "notifications" => vec![
            ("notifications", t("Notifications").into()),
            ("sounds", t("Alert sounds").into()),
        ],
        "voice" => vec![
            ("voice", t("Your voice").into()),
            ("camera", t("Camera").into()),
            ("screen", t("Screen share").into()),
            ("game-keys", t("Keys in games").into()),
        ],
        "feedback" => vec![
            ("feedback", t("Feedback").into()),
            ("reports", t("Reports & standing").into()),
        ],
        // lane plus: Feather and Your subscriptions while the store is open
        "plus" => plus::tabs(),
        _ => vec![],
    }
}

/// "Ctrl+Shift+KeyV" as people read it: "Ctrl+Shift+V"
pub fn key_name(bind: &str) -> String {
    voice_keys::caps(bind).join("+")
}

/// Zrzur Voice: only the entries a voice window needs, in one list
fn voice_groups(groups: Vec<Group>) -> Vec<Group> {
    let wanted = |id: &str| {
        crate::ui::voice_mode::SETTINGS
            .iter()
            .any(|(s, _)| *s == id)
    };
    vec![Group {
        title: String::new(),
        entries: groups
            .into_iter()
            .flat_map(|g| g.entries)
            .filter(|e| wanted(e.id))
            .collect(),
    }]
}

/// Closes the settings (a page with unsaved changes asks first)
fn close_button(p: &Palette, state: Entity<AppState>) -> gpui::Stateful<gpui::Div> {
    parts::toolbar_button(p, "settings-close", L::X, 20.)
        .tooltip(crate::ui::kit::tooltip::tooltip(t("Close").into_owned()))
        .on_click(move |_, _, cx| {
            if !leave_guard::hold_back(cx) {
                state.update(cx, |s, cx| s.close_settings(cx));
            }
        })
}

pub struct SettingsView {
    state: Entity<AppState>,
    target: SettingsTarget,
    pages: HashMap<String, AnyView>,
    focus: FocusHandle,
}

impl SettingsView {
    pub fn new(
        state: Entity<AppState>,
        target: SettingsTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        cx.subscribe(&state, |this, _, ev: &StateEvent, cx| {
            if matches!(ev, StateEvent::LanguageChanged) {
                // texts are read when pages are made: make them again
                this.pages.clear();
                cx.notify();
            }
        })
        .detach();
        // lane plus: the Billing group needs the plans
        crate::ui::modals::plus::ensure(&state, cx);
        Self {
            state,
            target: normalize(target),
            pages: HashMap::new(),
            focus,
        }
    }

    pub fn set_target(&mut self, target: SettingsTarget, cx: &mut Context<Self>) {
        let target = normalize(target);
        if self.target != target {
            self.target = target;
            cx.notify();
        }
    }

    fn page_id(&self) -> String {
        match &self.target {
            SettingsTarget::User(p) => format!("user:{p}"),
            SettingsTarget::Server { server, page } => format!("server:{server}:{page}"),
            SettingsTarget::Channel { channel, page } => format!("channel:{channel}:{page}"),
        }
    }

    fn page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyView {
        let id = self.page_id();
        if let Some(v) = self.pages.get(&id) {
            return v.clone();
        }
        let state = self.state.clone();
        let view: AnyView = match &self.target {
            SettingsTarget::User(p) => match p.as_str() {
                "account" => cx
                    .new(|cx| account::AccountPage::new(state, window, cx))
                    .into(),
                "sessions" => cx
                    .new(|cx| sessions::SessionsPage::new(state, window, cx))
                    .into(),
                "encryption" => cx
                    .new(|cx| encryption::EncryptionPage::new(state, window, cx))
                    .into(),
                "profile" => cx
                    .new(|cx| profile::ProfilePage::new(state, window, cx))
                    .into(),
                "privacy" | "ignored" | "my-data" => cx
                    .new(|cx| privacy::PrivacyPage::new(state, p.clone(), cx))
                    .into(),
                "blocked" => cx.new(|cx| blocked::BlockedPage::new(state, cx)).into(),
                "appearance" => cx
                    .new(|cx| appearance::AppearancePage::new(state, cx))
                    .into(),
                "language" => cx.new(|cx| language::LanguagePage::new(state, cx)).into(),
                // lane setx: with "Events" (`EventNotices`) under it
                "notifications" => cx
                    .new(|cx| event_notices::NotificationsWithEvents::new(state, cx))
                    .into(),
                "voice" => cx
                    .new(|cx| crate::ui::voice_settings::VoiceSettingsPage::new(state, cx))
                    .into(),
                "streaming" => cx.new(|cx| streaming::StreamingPage::new(state, cx)).into(),
                "native" => cx.new(|cx| native::NativePage::new(state, cx)).into(),
                "overlay" if crate::overlay::settings_rows::available() => {
                    match crate::overlay::settings_rows::view(cx) {
                        Some(v) => v.into(),
                        None => cx.new(|cx| native::NativePage::new(state, cx)).into(),
                    }
                }
                // lane setx
                "connected-apps" => cx
                    .new(|cx| connected_apps::ConnectedAppsPage::new(state, cx))
                    .into(),
                "screen-layout" => cx
                    .new(|cx| screen_layout::ScreenLayoutPage::new(state, window, cx))
                    .into(),
                "camera" => cx.new(|cx| voice_camera::CameraPage::new(state, cx)).into(),
                "screen" => cx
                    .new(|cx| voice_screen::ScreenSharePage::new(state, cx))
                    .into(),
                "game-keys" => cx.new(|cx| voice_keys::GameKeysPage::new(state, cx)).into(),
                "reports" => cx.new(|cx| reports::ReportsPage::new(state, cx)).into(),
                "badges" => cx.new(|cx| my_badges::MyBadgesPage::new(state, cx)).into(),
                "feedback/report" => cx
                    .new(|cx| bug_report::BugReportPage::new(state, window, cx))
                    .into(),
                "activity" => cx.new(|cx| activity::ActivityPage::new(state, cx)).into(),
                "connections" => cx
                    .new(|cx| connections::ConnectionsPage::new(state, cx))
                    .into(),
                // lane routes: `StickerList own` (no server: your own stickers)
                "stickers" => cx
                    .new(|cx| server::stickers::StickersPage::new(state, String::new(), window, cx))
                    .into(),
                // lane routes: Contact support, a new ticket, one ticket
                other if support::is_support(other) => support::page(state, other, window, cx),
                "plus" | "subscriptions" => plus::page(state, p, window, cx),
                other => cx
                    .new(|cx| pages::StaticPage::new(state, other.to_owned(), cx))
                    .into(),
            },
            SettingsTarget::Server { server, page } => {
                server::page(state, server.clone(), page.clone(), window, cx)
            }
            SettingsTarget::Channel { channel, page } => {
                server::channel::page(state, channel.clone(), page.clone(), window, cx)
            }
        };
        self.pages.insert(id, view.clone());
        view
    }

    fn close(&mut self, _: &CloseSettings, _: &mut Window, cx: &mut Context<Self>) {
        // (lane setx) held back while a save bar has changes
        if leave_guard::hold_back(cx) {
            return;
        }
        self.state.update(cx, |s, cx| s.close_settings(cx));
    }

    fn groups(&self, cx: &gpui::App) -> Vec<Group> {
        match &self.target {
            SettingsTarget::User(_) => user_groups(),
            // the web's `list()`: pages you may not open are left out
            SettingsTarget::Server { server, .. } => {
                server::groups_for(self.state.read(cx), server)
            }
            SettingsTarget::Channel { channel, .. } => {
                server::channel::groups_for(self.state.read(cx), channel)
            }
        }
    }

    /// `title()` of sub-pages the sidebar does not list (`roles/<id>`…).
    fn sub_title(&self, cx: &gpui::App) -> Option<String> {
        let s = self.state.read(cx);
        match &self.target {
            // lane setx: pages reached from another page (`UserSettings.tsx` title())
            SettingsTarget::User(page) => match page.as_str() {
                "screen-layout" => Some(t("Screen layout").into_owned()),
                "feedback/report" => Some(t("Report a bug").into_owned()),
                // lane routes: pages under Contact support
                other if other.starts_with("support/") => support::title(other),
                _ => None,
            },
            SettingsTarget::Server { server, page } => {
                server::form_title(cx, server, page).or_else(|| server::title(s, server, page))
            }
            SettingsTarget::Channel { channel, page } => server::channel::title(s, channel, page),
        }
    }

    fn current(&self) -> &str {
        match &self.target {
            SettingsTarget::User(p) => p,
            SettingsTarget::Server { page, .. } => page,
            SettingsTarget::Channel { page, .. } => page,
        }
    }

    /// The sidebar entry that holds the current page.
    fn owner<'a>(&self, groups: &'a [Group]) -> Option<&'a Entry> {
        let cur = self.current();
        let find = |cur: &str| {
            groups
                .iter()
                .flat_map(|g| &g.entries)
                .find(|e| e.id == cur || e.pages.contains(&cur))
        };
        // a link with an older page name ("audit"): the page opened, but
        // without its title and its row in the list
        find(cur).or_else(|| {
            matches!(self.target, SettingsTarget::Server { .. })
                .then(|| find(&server::resolve(cur)))
                .flatten()
        })
    }
}

/// Old page ids (from before the tabs) to the web's ids.
fn normalize(target: SettingsTarget) -> SettingsTarget {
    match target {
        SettingsTarget::User(p) => SettingsTarget::User(
            match p.as_str() {
                "devices" => "sessions",
                "notification" => "notifications",
                "emojis" => "emoji",
                other => other,
            }
            .to_owned(),
        ),
        SettingsTarget::Server { server, page } => {
            let page = if page == "emojis" {
                "emoji".to_owned()
            } else {
                page
            };
            SettingsTarget::Server { server, page }
        }
        other => other,
    }
}

impl Focusable for SettingsView {
    fn focus_handle(&self, _: &gpui::App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for SettingsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // (lane screens) the phone layout follows a resize while settings are open
        crate::ui::screens::follow_window(window, cx);
        let p = colors(cx);
        let groups = self.groups(cx);
        // lane plus: the Billing group, shown like the web
        let groups = plus::with_billing(groups, matches!(self.target, SettingsTarget::User(_)), cx);
        let groups = if crate::ui::voice_mode::on() {
            voice_groups(groups)
        } else {
            groups
        };
        let page = self.page(window, cx);
        // (lane features) web: every settings page opens at its top; the
        // shared scroll is set back when the page changes
        {
            thread_local! { static SHOWN: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) }; }
            let id = self.page_id();
            if SHOWN.with(|s| s.replace(id.clone()) != id) {
                setx_dev::content_scroll().set_offset(gpui::point(px(0.), px(0.)));
            }
        }
        let _rtl = is_rtl();
        let sidebar = self.sidebar(&p, &groups, cx);
        let content = self.content(&p, &groups, page, cx);
        // (lane screens) phones: the list or the page (Sidebar.tsx / Content.tsx `_phone`)
        let phone = crate::ui::screens::phone();
        let list = crate::ui::screens::settings_list_shown();

        crate::ui::kit::hrow()
            .id("settings")
            .key_context("Settings")
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::close))
            .size_full()
            .items_start()
            .bg(p.bg_app)
            .when(!phone || list, |d| d.child(sidebar))
            .when(!phone || !list, |d| d.child(content))
    }
}

impl SettingsView {
    /// `SettingsSidebar`: Base (flex 1 0 218px, 8px on the start side, the
    /// list pushed to the end) around a 236px column (24/16 padding).
    fn sidebar(
        &self,
        p: &Palette,
        groups: &[Group],
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let rtl = is_rtl();
        let cur = self.current().to_owned();
        // prepend: the account card (user) or the server card (server)
        let prepend = match &self.target {
            SettingsTarget::User(_) => {
                account_card(p, &self.state, cur == "account", cx).into_any_element()
            }
            SettingsTarget::Server { server, .. } => {
                server_card(p, &self.state, server, cx).into_any_element()
            }
            SettingsTarget::Channel { channel, .. } => {
                let s = self.state.read(cx);
                // lane setx: a category's own card (`CategoryCard`)
                server::category_card::card(s, p, channel)
                    .unwrap_or_else(|| server::channel::card(s, p, channel).into_any_element())
            }
        };
        // Column gap="s" around the card and an empty div: 6 below the card
        let small = crate::ui::voice_mode::on();
        let phone = crate::ui::screens::phone();
        let mut list = v_flex()
            .w_full()
            .gap(px(15.))
            // the list is the whole screen here: its title and the way out
            .when(phone, |d| {
                d.child(
                    crate::ui::kit::hrow()
                        .w_full()
                        .pl(px(8.))
                        .child(
                            text(
                                t("Settings").into_owned(),
                                20.,
                                28.,
                                FontWeight::BOLD,
                                p.fg_primary,
                            )
                            .flex_1()
                            .when(rtl, |d| d.text_right()),
                        )
                        .child(close_button(p, self.state.clone())),
                )
            })
            .when(!small, |d| {
                d.child(v_flex().gap(px(6.)).child(prepend).child(div()))
            });
        for g in groups {
            let mut col = v_flex().gap(px(8.));
            if !g.title.is_empty() {
                col = col.child(
                    text(g.title.clone(), 13., 20., FontWeight::SEMIBOLD, p.fg_muted)
                        .mx(px(8.))
                        .when(rtl, |d| d.ml(px(20.)).text_right())
                        .when(!rtl, |d| d.mr(px(20.)))
                        .mb(px(4.))
                        .truncate(),
                );
            }
            let mut rows = v_flex().gap(px(6.));
            for e in &g.entries {
                let selected = e.id == cur || e.pages.contains(&cur.as_str());
                let button = sidebar_button(p, e, selected, self.state.clone(), &self.target);
                rows = if selected {
                    rows.child(
                        div()
                            .relative()
                            .child(button)
                            .child(show_in_list(format!("{:?} {}", self.target, e.id))),
                    )
                } else {
                    rows.child(button)
                };
            }
            list = list.child(col.child(rows));
        }
        if small {
            let state = self.state.clone();
            list = list.child(
                parts::button(
                    p,
                    "settings-whole",
                    t("All settings in the whole app"),
                    parts::Variant::Tonal,
                )
                .on_click(move |_, _, cx| {
                    state.update(cx, |s, cx| {
                        s.open_settings(SettingsTarget::User("account".into()), cx)
                    })
                }),
            );
        }
        if !small && matches!(self.target, SettingsTarget::User(_)) {
            list = list.child(version_lines(p));
        }
        crate::ui::kit::hrow()
            .id("settings-side")
            .flex_grow_1()
            .flex_shrink_0()
            .flex_basis(px(218.))
            .h_full()
            .items_start()
            // the list at the row's end, beside the page (`justify-content:
            // flex-end`), so list and page stay one group in the middle of a
            // wide window in both directions
            .when(rtl, |d| d.pr(px(8.)))
            .when(!rtl, |d| d.pl(px(8.)))
            .map(crate::ui::kit::justify_row_end)
            .overflow_y_scroll()
            .track_scroll(&side_scroll())
            // (lane screens) phones: the list is the screen (`width: 100%`, 12 px in)
            .map(|d| {
                if crate::ui::screens::phone() {
                    d.w_full()
                        .px(px(12.))
                        .child(v_flex().w_full().pt(px(12.)).pb(px(32.)).child(list))
                } else {
                    d.child(
                        v_flex()
                            .w(px(236.))
                            .flex_none()
                            .pt(px(24.))
                            .pb(px(16.))
                            .child(list),
                    )
                }
            })
    }

    /// `SettingsContent`: the page panel on the frame (`--z-bg-shell`, 1px
    /// subtle border on top and start, 10px start-top radius); the column
    /// (max 920, 32/40 padding, gap 24) with title, description, tabs and
    /// the page; the action rail with the close button.
    fn content(
        &self,
        p: &Palette,
        groups: &[Group],
        page: AnyView,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let rtl = is_rtl();
        let hidden = match (&self.target, self.owner(groups)) {
            (SettingsTarget::Server { page, .. }, None) => server::hidden_entry(page),
            _ => None,
        };
        let owner = self.owner(groups).or(hidden.as_ref());
        let sub = self.sub_title(cx);
        let description = if sub.is_some() {
            None
        } else {
            owner.and_then(|e| e.description.clone())
        };
        let title = sub
            .or_else(|| owner.map(|e| e.label.clone()))
            .unwrap_or_default();
        let tabs = match (&self.target, owner) {
            (SettingsTarget::User(_), Some(e)) => user_tabs(e.id),
            _ => vec![],
        };
        let cur = self.current().to_owned();
        let state = self.state.clone();
        let target = self.target.clone();
        // (lane setx) the unsaved-changes guard follows the open page
        leave_guard::on_page(&format!("{:?}", self.target));
        let target_now = self.target.clone();

        // (lane screens) phones: back to the settings list
        let back = crate::ui::screens::phone().then(|| {
            parts::toolbar_button(
                p,
                "settings-back",
                if rtl { L::ArrowRight } else { L::ArrowLeft },
                20.,
            )
            .on_click(|_, _, cx| crate::ui::screens::settings_page(false, cx))
        });
        let mut column = v_flex()
            .w_full()
            .gap(px(24.))
            .children(back.map(|b| {
                crate::ui::kit::hrow()
                    .w_full()
                    .child(b)
                    .child(div().flex_1())
                    .child(close_button(p, self.state.clone()))
            }))
            .child(
                v_flex()
                    .gap(px(4.))
                    .child(
                        text(title, 22., 30., FontWeight::BOLD, p.fg_primary)
                            .when(rtl, |d| d.text_right()),
                    )
                    .when_some(description, |d, s| {
                        d.child(
                            text(
                                parts::rtl_sentence(s.into()),
                                15.,
                                24.,
                                FontWeight::NORMAL,
                                p.fg_secondary,
                            )
                            .when(rtl, |d| d.text_right()),
                        )
                    }),
            );
        let body = div().w_full().child(page);
        if tabs.is_empty() {
            column = column.child(body);
        } else {
            let bar = parts::text_tabs(p, &tabs, &cur, move |id, _, cx| {
                let next = match &target {
                    SettingsTarget::User(_) => SettingsTarget::User(id.to_owned()),
                    SettingsTarget::Server { server, .. } => SettingsTarget::Server {
                        server: server.clone(),
                        page: id.to_owned(),
                    },
                    SettingsTarget::Channel { channel, .. } => SettingsTarget::Channel {
                        channel: channel.clone(),
                        page: id.to_owned(),
                    },
                };
                if next != target_now && leave_guard::hold_back(cx) {
                    return;
                }
                state.update(cx, |s, cx| s.open_settings(next, cx));
            });
            column = column.child(v_flex().w_full().gap(px(15.)).child(bar).child(body));
        }
        column = column.child(div().min_h(px(80.)));
        // Content.tsx: each settings page animates in when it opens
        // (area "settings": glide 180ms; only with Animations on)
        let column = crate::ui::kit::presence::enter_on_change(
            column.mb(px(40.)),
            "settings-page-motion",
            self.page_id(),
            crate::ui::kit::motion::MotionArea::Settings,
            cx,
        );

        let state = self.state.clone();
        let _ = cx;
        crate::ui::kit::hrow()
            .flex_grow_1()
            .flex_shrink_1()
            .flex_basis(px(800.))
            .min_w_0()
            .h_full()
            .items_start()
            .bg(p.bg_chat)
            .border_t_1()
            .border_color(parts::border_subtle())
            .when(rtl, |d| d.border_r_1().rounded_tr(px(10.)))
            .when(!rtl, |d| d.border_l_1().rounded_tl(px(10.)))
            .child(
                // (fixI) no scrollbar in settings (Maher 2026-12-19): the page
                // scrolls with the wheel; bars are only on the chat and the
                // member list (ui/scrolling.rs)
                div()
                    .relative()
                    .w_full()
                    .max_w(px(920.))
                    .flex_shrink_1()
                    .min_w_0()
                    .h_full()
                    .child(
                        div()
                            .id("settings-content")
                            .size_full()
                            .overflow_y_scroll()
                            // lane setx: the dev command `settings-scroll` moves it
                            .track_scroll(&setx_dev::content_scroll())
                            // (lane screens) Content.tsx `_tablet: { padding: 16px }`
                            .child(
                                div()
                                    .w_full()
                                    .map(|d| {
                                        if crate::ui::screens::desktop() {
                                            d.px(px(40.)).pt(px(32.)).pb(px(32.))
                                        } else {
                                            d.p(px(16.))
                                        }
                                    })
                                    .child(column),
                            ),
                    ),
            )
            // phones: the button is beside the back arrow, the page has the whole width
            .when(!crate::ui::screens::phone(), |d| {
                d.child(
                    v_flex()
                        .flex_grow_1()
                        .flex_shrink_0()
                        .min_w(px(64.))
                        .pt(px(24.))
                        .px(px(16.))
                        .when(rtl, |d| d.items_end())
                        .child(close_button(p, state)),
                )
            })
    }
}

thread_local! {
    /// The side list's scroll, and the page it was last brought to.
    static SIDE: (gpui::ScrollHandle, std::cell::RefCell<String>) = Default::default();
}

fn side_scroll() -> gpui::ScrollHandle {
    SIDE.with(|s| s.0.clone())
}

/// Over the open page's row: brings it into the list's view once when a page
/// opens from elsewhere (a link, a menu) and its row is out of sight.
fn show_in_list(page: String) -> impl IntoElement {
    gpui::canvas(
        move |row, window, _| {
            if SIDE.with(|s| s.1.replace(page.clone()) == page) {
                return;
            }
            let list = side_scroll();
            let view = list.bounds();
            let off = if row.bottom() > view.bottom() - px(24.) {
                view.bottom() - px(24.) - row.bottom()
            } else if row.top() < view.top() + px(24.) {
                view.top() + px(24.) - row.top()
            } else {
                return;
            };
            let mut at = list.offset();
            at.y = (at.y + off).clamp(-list.max_offset().y, px(0.));
            list.set_offset(at);
            window.on_next_frame(|window, _| window.refresh());
        },
        |_, _, _, _| {},
    )
    .absolute()
    .inset_0()
}

/// `SidebarButton`: 34 high, 10px padding, radius 6, 15/500 secondary text
/// with a 20px muted icon 10px before it; hover `--z-nav-hover`; the open
/// page `--z-nav-selected`, 600 weight, accent icon and a 3px accent bar
/// 8px from top and bottom on the start side. 12px clear at the end.
fn sidebar_button(
    p: &Palette,
    e: &Entry,
    selected: bool,
    state: Entity<AppState>,
    target: &SettingsTarget,
) -> impl IntoElement + use<> {
    let rtl = is_rtl();
    // a small window: the rows are as wide as what stands under them
    let end = if crate::ui::screens::phone() { 0. } else { 12. };
    let id = e.id;
    let target = target.clone();
    let (hover, hover_fg) = (p.hover, p.fg_primary);
    let (fg, icon_color) = if e.danger {
        (parts::danger(p), parts::danger(p))
    } else if selected {
        (p.fg_primary, p.accent_text)
    } else {
        (p.fg_secondary, parts::icon_muted())
    };
    let selected_bg = p.selected;
    hrow()
        .id(SharedString::from(format!("settings-{id}")))
        .relative()
        .min_w_0()
        .h(px(34.))
        .px(px(10.))
        .when(rtl, |d| d.ml(px(end)))
        .when(!rtl, |d| d.mr(px(end)))
        .gap(px(10.))
        .items_center()
        .rounded(px(6.))
        .cursor_pointer()
        .text_size(px(15.))
        .line_height(px(22.5))
        .font_weight(if selected {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::MEDIUM
        })
        .text_color(fg)
        .when(selected, |d| d.bg(selected_bg))
        .when(!selected, |d| {
            d.hover(move |d| {
                d.bg(hover)
                    .text_color(if e_danger(id) { fg } else { hover_fg })
            })
        })
        .when(selected && !e.danger, |d| {
            d.child(
                div()
                    .absolute()
                    .top(px(8.))
                    .bottom(px(8.))
                    .when(rtl, |d| d.right_0())
                    .when(!rtl, |d| d.left_0())
                    .w(px(3.))
                    .rounded(px(2.))
                    .bg(crate::ui::frame::tok::current().accent_fill),
            )
        })
        .on_click(move |_, window, cx| {
            // (lane screens) phones: the page takes the screen, with a way back
            crate::ui::screens::settings_page(true, cx);
            // a channel's last entry opens the delete dialog (`ChannelSettings` list)
            if let SettingsTarget::Channel { channel, .. } = &target
                && id == "delete"
            {
                let s = state.read(cx);
                if !s.store.channels.contains_key(channel)
                    && let Some((server, _)) = server::channel::find_category(s, channel)
                {
                    let server = server.to_owned();
                    let st = state.clone();
                    server::channel::category::delete(
                        window,
                        cx,
                        &state,
                        &server,
                        channel,
                        Some(Box::new(move |_, cx| {
                            st.update(cx, |s, cx| s.close_settings(cx))
                        })),
                    );
                } else {
                    server::channel::delete(window, cx, &state, channel);
                }
                return;
            }
            // (fixA) the blog's newest posts in a window of the app
            if id == "whats-new" {
                crate::ui::modals::misc::open_whats_new(window, cx, &state);
                return;
            }
            state.update(cx, |s, cx| match id {
                "logout" => {
                    s.close_settings(cx);
                    s.sign_out(cx);
                }
                // (lane routes) the web navigates to /developers in the app
                "developers" => {
                    s.close_settings(cx);
                    s.navigate(crate::state::Route::Developers { path: vec![] }, cx);
                }
                _ => {
                    let next = match &target {
                        SettingsTarget::User(_) => SettingsTarget::User(id.to_owned()),
                        SettingsTarget::Server { server, .. } => SettingsTarget::Server {
                            server: server.clone(),
                            page: id.to_owned(),
                        },
                        SettingsTarget::Channel { channel, .. } => SettingsTarget::Channel {
                            channel: channel.clone(),
                            page: id.to_owned(),
                        },
                    };
                    // (lane setx) held back while a save bar has changes
                    if next != target && leave_guard::hold_back(cx) {
                        return;
                    }
                    s.open_settings(next, cx);
                }
            })
        })
        // (lane icons) UserSettings.tsx: the Feather row shows the Plus
        // badge's own art (`<BadgeMark id="plus" />`, sm = 20), not a glyph
        .child(match (e.id, crate::ui::profile::badges::picture("plus")) {
            ("plus", Some(pic)) => gpui::img(pic).size(px(20.)).flex_none().into_any_element(),
            _ => Icon::new(e.icon)
                .size(px(20.))
                .flex_none()
                .text_color(icon_color)
                .into_any_element(),
        })
        .child(
            div()
                .flex_1()
                .min_w_0()
                .pr(px(8.))
                .truncate()
                .when(rtl, |d| d.text_right())
                .child(e.label.clone()),
        )
}

fn e_danger(id: &str) -> bool {
    id == "logout"
}

/// `AccountCard`: a flat sidebar row (56 high, 8px padding, radius 10, 4px
/// below) with the avatar (36 in a 2px padded ring, accent when the
/// account page is open), the name (14/600) and "My account" (12/500,
/// accent text when open).
fn account_card(
    p: &Palette,
    state: &Entity<AppState>,
    selected: bool,
    cx: &mut Context<SettingsView>,
) -> impl IntoElement {
    let rtl = is_rtl();
    let s = state.read(cx);
    let me = s.store.me();
    let name = me
        .map(|u| crate::ui::people::name_in(&s.store, &u.id, None))
        .unwrap_or_default();
    let pic = me.and_then(|u| user_avatar(s, &u.id, None));
    let presence = presence_of(p, me);
    let style = me.and_then(|u| u.style.as_ref());
    let look = crate::ui::profile::name_style::NameLook::of(style, true);
    let hover = p.hover;
    let st = state.clone();
    let ring = if selected {
        p.accent
    } else {
        gpui::transparent_black()
    };
    hrow()
        .id("settings-account-card")
        .group("settings-account-card")
        .min_h(px(56.))
        .p(px(8.))
        .when(rtl, |d| d.ml(px(12.)))
        .when(!rtl, |d| d.mr(px(12.)))
        .mb(px(4.))
        .gap(px(10.))
        .items_center()
        .rounded(px(10.))
        .cursor_pointer()
        .hover(move |d| d.bg(hover))
        .on_click(move |_, _, cx| {
            if selected || !leave_guard::hold_back(cx) {
                st.update(cx, |s, cx| {
                    s.open_settings(SettingsTarget::User("account".into()), cx)
                });
            }
        })
        .child(
            div()
                .flex_none()
                .p(px(2.))
                .rounded_full()
                .shadow(vec![BoxShadow {
                    color: ring,
                    offset: point(px(0.), px(0.)),
                    blur_radius: px(0.),
                    spread_radius: px(2.),
                    inset: false,
                }])
                .child(crate::ui::profile::worn::person(
                    s,
                    style,
                    36.,
                    "settings-account",
                    pic,
                    Some(presence),
                    crate::ui::avatar::Ring::on(p.bg_app).hover("settings-account-card", hover),
                    p,
                    cx,
                )),
        )
        .child(
            v_flex()
                .min_w_0()
                .flex_1()
                .child(
                    if look.font.is_some() || look.has_own_colour() || look.effect.is_some() {
                        div()
                            .overflow_hidden()
                            .map(crate::ui::profile::name_style::room)
                            .child(crate::ui::profile::name_style::styled_name(
                                name,
                                look,
                                14.,
                                18.,
                                FontWeight::SEMIBOLD,
                                p.fg_primary,
                            ))
                    } else {
                        crate::ui::settings::parts::text_one(
                            name,
                            14.,
                            18.,
                            FontWeight::SEMIBOLD,
                            p.fg_primary,
                        )
                        .truncate()
                        .when(rtl, |d| d.text_right())
                    },
                )
                .child(
                    text(
                        t("My account"),
                        12.,
                        16.,
                        FontWeight::MEDIUM,
                        if selected { p.accent_text } else { p.fg_muted },
                    )
                    .when(rtl, |d| d.text_right()),
                ),
        )
}

/// `ServerCard`: the server's icon (36, rounded square), its name and
/// "Server settings"; min 48 high, 8px padding, 10px gap, 4px below.
fn server_card(
    p: &Palette,
    state: &Entity<AppState>,
    server: &str,
    cx: &mut Context<SettingsView>,
) -> impl IntoElement {
    let rtl = is_rtl();
    let s = state.read(cx);
    let srv = s.store.servers.get(server);
    let name = srv.map(|s| s.name.clone()).unwrap_or_default();
    // server icons are one rounded square everywhere: the one helper
    let url = srv
        .and_then(|v| v.icon.as_ref())
        .and_then(|f| crate::ui::avatar::file_url(s, f));
    let icon = crate::ui::frame::server_icon_on(url, &name, 36., p.boxed);
    hrow()
        .min_h(px(48.))
        .p(px(8.))
        .when(rtl, |d| d.ml(px(12.)))
        .when(!rtl, |d| d.mr(px(12.)))
        .mb(px(4.))
        .gap(px(10.))
        .items_center()
        .child(div().flex_none().size(px(36.)).child(icon))
        .child(
            v_flex()
                .min_w_0()
                .flex_1()
                .child(
                    crate::ui::settings::parts::text_one(
                        name,
                        14.,
                        18.,
                        FontWeight::SEMIBOLD,
                        p.fg_primary,
                    )
                    .truncate()
                    .when(rtl, |d| d.text_right()),
                )
                .child(
                    text(
                        t("Server settings"),
                        12.,
                        16.,
                        FontWeight::MEDIUM,
                        p.fg_muted,
                    )
                    .when(rtl, |d| d.text_right()),
                ),
        )
}

/// The `append` under the user settings list: app version with its
/// release badge, then the source and notices links, half strong.
fn version_lines(p: &Palette) -> impl IntoElement {
    let link = |id: &'static str, label: String, url: &'static str| {
        div()
            .id(id)
            .cursor_pointer()
            .hover(|d| d.underline())
            .on_click(move |_, _, cx| cx.open_url(url))
            .child(label)
    };
    v_flex()
        .w_full()
        .text_size(px(12.))
        .line_height(px(16.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(p.fg_primary)
        .child(
            hrow()
                .gap(px(4.))
                .items_center()
                // (fixE) `line`: in Arabic the colon ends the label on the left
                .child(
                    div()
                        .font_weight(FontWeight::BOLD)
                        .child(crate::ui::dir_text::line(t("App version:"))),
                )
                // the product version (26.6.0-beta.1), left to right in every language
                .child(format!(
                    "\u{2066}{}\u{2069}",
                    crate::platform::identity::VERSION
                ))
                .child(
                    div()
                        .h(px(16.))
                        .px(px(6.))
                        .rounded(px(999.))
                        .border_1()
                        .border_color(crate::ui::frame::tok::current().border_soft)
                        .bg(p.boxed)
                        .text_size(px(11.))
                        .line_height(px(14.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.fg_secondary)
                        .child(t("Beta").into_owned()),
                ),
        )
        .child(
            hrow()
                .gap(px(4.))
                .child(t("Zrzur for Desktop").into_owned())
                .child(format!(
                    "\u{2066}{}\u{2069}",
                    crate::platform::identity::VERSION
                )),
        )
        .child(
            // on the start side like the lines above (a physical
            // `justify_start` put it on the left in Arabic), wrapping
            // inside the list's width
            hrow()
                .flex_wrap()
                .gap(px(6.))
                .opacity(0.5)
                .child(link(
                    "settings-source",
                    t("Source code").into_owned(),
                    "https://github.com/zrzur",
                ))
                .child(link(
                    "settings-notices",
                    t("Third-party notices").into_owned(),
                    "https://github.com/zrzur",
                )),
        )
}

/// Kept for pages outside this folder (voice settings): a titled panel.
pub fn section(p: &Palette, title: impl Into<String>, body: impl IntoElement) -> impl IntoElement {
    parts::section(title.into()).bare().child(body).render(p)
}

/// A rounded card row (older server pages use it until they are ported).
pub fn card(p: &Palette) -> gpui::Div {
    crate::ui::kit::hrow()
        .w_full()
        .p_3()
        .gap_3()
        .rounded(px(8.))
        .bg(p.card)
}

/// The group heading with the web's context (server settings groups).
pub fn group_title(ctx: &str, key: &str) -> String {
    t_ctx(ctx, key).into_owned()
}

// ------------------------------------------------------------- server pages API
//
// Server and channel settings live in `server` (owned by the server
// settings port). The frame asks it for two things:
//
// - `server::groups() -> Vec<Group>`: the sidebar (each [`Entry`] with its
//   icon, label and the page's one-line `description`, shown under the
//   title as the web's `PageDescription`);
// - `server::page(state, server_id, page_id, window, cx) -> AnyView`: the
//   page's view, drawn inside the content column (title, description and
//   close button come from the frame).
//
// Build pages from [`parts`]: `parts::section(title).row(parts::row(..))`,
// `parts::toggle`, `parts::select`, `parts::row_button`, `parts::text_tabs`.

/// The sidebar groups of server settings (see `server::groups`).
pub fn server_groups() -> Vec<Group> {
    server::groups()
}

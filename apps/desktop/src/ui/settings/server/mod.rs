//! Server settings and channel settings, ported one to one from the web's
//! `app/interface/settings/ServerSettings.tsx`, `ChannelSettings.tsx`,
//! `settings/server/**` and `settings/channel/**`.
//!
//! | web                                         | here                          |
//! |---------------------------------------------|-------------------------------|
//! | `ServerSettings.tsx` `list()`               | [`groups_for`], [`groups`]    |
//! | `ServerSettings.tsx` `render()`, `title()`  | [`page`], [`title`]           |
//! | `server/layout.tsx`, `pageSave.tsx`, `permissionNeed.ts`, `access.ts` | [`layout`] |
//! | `server/pages.tsx` `OverviewPage` + `Overview.tsx`, `ServerDefaultNotifications`, `ServerOwnership`, `ServerPreview` | [`overview`] |
//! | `server/pages.tsx` `RolesPage` + `roles/ServerRoleOverview.tsx` | [`roles`] |
//! | `roles/ServerRoleEditor.tsx`, `roles/ViewAsRoleRow.tsx` `EveryoneRoleEditor` | [`role_editor`] |
//! | `channel/permissions/ChannelPermissionsEditor.tsx`, `dangerous.ts` | [`permissions`] |
//! | `ChannelSettings.tsx`, `settings/channel/**` | [`channel`] |
//!
//! Sub-pages use the web's addresses: `roles/<id>`, `roles/default`, and
//! (until the frame has a channel target) `channel/<id>/<page>`.

pub mod app_page;
pub mod applications;
pub mod applications_form;
pub mod apps;
/// (lane setx) Apps → Zrzur Assistant
pub mod assistant;
pub mod audit;
pub mod channel;
pub mod channels;
pub mod emoji;
pub mod features;
pub mod invites;
pub mod joining;
pub mod layout;
// lane setx
pub mod category_card;
pub mod lobby;
pub mod members;
pub mod overview;
pub mod permissions;
pub mod role_editor;
pub mod roles;
pub mod safety;
pub mod server_tag;
pub mod soundboard;
pub mod stickers;
pub mod tickets;
pub mod tournaments;
pub mod verified_server;
pub mod wings;

use gpui::{AnyView, AppContext, Entity, Window};
use gpui_kit_assets::IconName as L;
use zrzur_i18n::{t, t_ctx};

use super::{Entry, Group};
use crate::state::AppState;
use layout::bits;

/// `ServerSettings.tsx` `page(id, icon, title, description)`.
fn e(id: &'static str, icon: L, label: String, description: &str) -> Entry {
    Entry {
        id,
        pages: &[],
        icon,
        label,
        description: Some(t(description).into_owned()),
        danger: false,
    }
}

/// The web's old page ids and addresses (`registry.ts` `ALIASES`) to
/// where they open now; a `#section` part is dropped.
pub fn resolve(page: &str) -> String {
    let to = match page {
        "access" | "access#join-mode" | "joining#join-mode" | "privacy" => "joining",
        "access#verification" | "verification" => "joining",
        "access/requests" | "join_requests" | "requests" => "joining/requests",
        "newcomers"
        | "newcomers#rules"
        | "newcomers#on-join"
        | "newcomers#questions"
        | "rules"
        | "autorole"
        | "welcome" => "joining",
        "bans" => "members",
        "emergency" | "emergency#emergency" | "filters" | "safety#emergency" => "safety",
        "danger" | "ownership" | "profile" => "overview",
        "joining#lobby" | "joining/lobby" => "lobby",
        "overview#discovery" | "overview#verified-server" | "discover" => "discovery",
        "overview#invites" | "members#invites" => "invites",
        "overview#features" | "overview#threads" | "overview#events" | "events" | "notices" => {
            "features"
        }
        "overview#tickets" | "features#tickets" => "tickets",
        "emojis" => "emoji",
        "sounds" | "emoji#soundboard" => "soundboard",
        "sticker" | "emoji#stickers" => "stickers",
        "audit" => "log",
        "tag" | "server_tag" => "server-tag",
        "perks" => "wings",
        "stats" | "analytics" => "insights",
        "bots" | "webhooks" => "apps",
        other => other.split('#').next().unwrap_or(other),
    };
    to.to_owned()
}

/// `ServerSettings.tsx` `list()` for a person on a server: the groups and
/// pages in the web's order, hidden as the web hides them (Tickets,
/// Applications, Tournaments, Lobby and Wings until switched on, pages
/// without the permission).
pub fn groups_for(s: &AppState, server: &str) -> Vec<Group> {
    use layout::{can_open_server_settings, can_see_members, have, is_owner};
    let manage = have(s, server, bits::MANAGE_SERVER);
    let any = can_open_server_settings(s, server);
    let srv = s.store.servers.get(server);
    let tickets_on = srv
        .and_then(|v| v.tickets.as_ref())
        .is_some_and(|t| t.enabled);
    let lobby_on = srv
        .and_then(|v| v.lobby.as_ref())
        .is_some_and(|l| l.enabled);
    let tournaments_on = srv
        .and_then(|v| v.tournaments.as_ref())
        .is_some_and(|x| x.enabled);
    let applications_on = srv
        .and_then(|v| v.applications.as_ref())
        .is_some_and(|x| x.enabled);
    let _ = is_owner;

    let mut out = vec![];
    let mut server_pages = vec![e(
        "overview",
        L::Info,
        t("Overview").into(),
        "Name, picture, description and notifications.",
    )];
    if have(s, server, bits::MANAGE_CHANNEL) {
        server_pages.push(e(
            "channels",
            L::Hash,
            t("Channels").into(),
            "The channels and their categories.",
        ));
    }
    if manage {
        server_pages.push(e(
            "features",
            L::SlidersHorizontal,
            t("Features").into(),
            "System messages, threads, and switching the server's features on.",
        ));
    }
    if tickets_on {
        server_pages.push(e(
            "tickets",
            L::Ticket,
            t_ctx("server-settings", "Tickets").into(),
            "Ticket rooms, panels, kinds, the first message and every rule.",
        ));
    }
    if manage && applications_on {
        server_pages.push(e(
            "applications",
            L::FileUser,
            t_ctx("server applications", "Applications").into(),
            "Forms members fill in to apply, who reviews them, and the roles given on acceptance.",
        ));
    }
    if manage && tournaments_on {
        server_pages.push(e(
            "tournaments",
            L::Trophy,
            t("Tournaments").into(),
            "Switching tournaments on, and what new ones start with.",
        ));
    }
    if manage {
        server_pages.push(e(
            "insights",
            L::ChartColumn,
            t_ctx("server insights", "Insights").into(),
            "Joins, messages and activity, day by day.",
        ));
    }
    out.push(Group {
        title: t_ctx("settings-group", "Server").into_owned(),
        entries: server_pages,
    });

    if any {
        let mut expression = vec![
            e(
                "emoji",
                L::FaceSlightlySmiling,
                t("Emoji").into(),
                "The server's own emoji.",
            ),
            e(
                "soundboard",
                L::Music,
                t("Soundboard").into(),
                "Short sounds members upload and play in voice calls.",
            ),
        ];
        if manage {
            expression.push(e(
                "server-tag",
                L::IdCardLanyard,
                t("Server tag").into(),
                "A short tag members can wear after their name.",
            ));
        }
        expression.push(e(
            "stickers",
            L::Sticker,
            t("Stickers").into(),
            "Pictures members send on their own.",
        ));
        out.push(Group {
            title: t("Expression").into_owned(),
            entries: expression,
        });

        let mut people = vec![];
        if can_see_members(s, server) || manage || have(s, server, bits::BAN_MEMBERS) {
            people.push(e(
                "members",
                L::Users,
                t("Members").into(),
                "Search, change roles, time out, kick or ban, and see who is banned.",
            ));
        }
        people.push(e(
            "roles",
            L::Key,
            t("Roles").into(),
            "Groups of members and what they may do.",
        ));
        // (lane dmove) the owner's page, where the move is switched on
        if crate::ui::discord_move::settings::listed(s, server) {
            people.push(e(
                "discord",
                L::CloudDownload,
                t("Discord").into(),
                "Move a server from Discord, and the roles members get back.",
            ));
        }
        out.push(Group {
            title: t_ctx("settings-group", "People").into_owned(),
            entries: people,
        });

        let mut joining = vec![
            e(
                "invites",
                L::Link,
                t("Invites").into(),
                "Your own short link, and every invite.",
            ),
            e(
                "joining",
                L::LogIn,
                t("Access").into(),
                "Who can get in, what they need before they can talk, the rules they accept and how they are welcomed.",
            ),
        ];
        if lobby_on {
            joining.push(e(
                "lobby",
                L::Hand,
                t_ctx("server-settings", "Lobby").into(),
                "What new members see first.",
            ));
        }
        joining.push(e(
            "discovery",
            L::Compass,
            t("Discovery").into(),
            "Whether people can find the server in Discover.",
        ));
        out.push(Group {
            title: t("Joining").into_owned(),
            entries: joining,
        });
    }

    let audit = have(s, server, bits::VIEW_AUDIT_LOGS);
    if manage || audit {
        let mut safety = vec![];
        if manage {
            safety.push(e(
                "safety",
                L::OctagonAlert,
                t("Protection").into(),
                "Pause the server during a raid, and filters that stop spam, bad words and unwanted links.",
            ));
        }
        if audit {
            safety.push(e(
                "log",
                L::RotateCcw,
                t("Audit log").into(),
                "Who changed what, and when.",
            ));
        }
        out.push(Group {
            title: t_ctx("server-settings", "Safety").into_owned(),
            entries: safety,
        });
    }

    // `levelShown(level) && manage()`: `billingAvailable` is `store_open()`
    // here (no `cx`); a level above 0 counts as `perksAvailable` with a level
    let level = srv
        .and_then(|v| v.supercharge.as_ref())
        .map(|x| x.level)
        .unwrap_or(0);
    let wings = manage && (crate::ui::modals::plus::store_open() || level > 0);
    if manage
        || have(s, server, bits::KICK_MEMBERS)
        || have(s, server, bits::MANAGE_WEBHOOKS)
        || wings
    {
        let mut more = vec![];
        if manage || have(s, server, bits::KICK_MEMBERS) || have(s, server, bits::MANAGE_WEBHOOKS) {
            more.push(e("apps", L::Bot, t("Apps").into(), "Bots and webhooks."));
        }
        if wings {
            more.push(e(
                "wings",
                L::Feather,
                t_ctx("server-settings", "Wings").into(),
                "The server's level and its perks.",
            ));
        }
        out.push(Group {
            title: t_ctx("settings-group", "More").into_owned(),
            entries: more,
        });
    }
    out
}

/// (lane routes) A page the sidebar hides (Tickets, Applications,
/// Tournaments, Lobby, Wings while off): the web still finds its entry
/// among the hidden ones for the page's title and description.
pub fn hidden_entry(page: &str) -> Option<Entry> {
    Some(match resolve(page).as_str() {
        "tickets" => e(
            "tickets",
            L::Ticket,
            t_ctx("server-settings", "Tickets").into(),
            "Ticket rooms, panels, kinds, the first message and every rule.",
        ),
        "applications" => e(
            "applications",
            L::FileUser,
            t_ctx("server applications", "Applications").into(),
            "Forms members fill in to apply, who reviews them, and the roles given on acceptance.",
        ),
        "tournaments" => e(
            "tournaments",
            L::Trophy,
            t("Tournaments").into(),
            "Switching tournaments on, and what new ones start with.",
        ),
        "lobby" => e(
            "lobby",
            L::Hand,
            t_ctx("server-settings", "Lobby").into(),
            "What new members see first.",
        ),
        "wings" => e(
            "wings",
            L::Feather,
            t_ctx("server-settings", "Wings").into(),
            "The server's level and its perks.",
        ),
        _ => return None,
    })
}

/// The full list without a person's permissions (the frame's older call).
pub fn groups() -> Vec<Group> {
    use zrzur_i18n::t_ctx;
    vec![
        Group {
            title: t_ctx("settings-group", "Server").into_owned(),
            entries: vec![
                e(
                    "overview",
                    L::Info,
                    t("Overview").into(),
                    "Name, picture, description and notifications.",
                ),
                e(
                    "channels",
                    L::Hash,
                    t("Channels").into(),
                    "The channels and their categories.",
                ),
                e(
                    "features",
                    L::SlidersHorizontal,
                    t("Features").into(),
                    "System messages, threads, and switching the server's features on.",
                ),
                e(
                    "insights",
                    L::ChartColumn,
                    t_ctx("server insights", "Insights").into(),
                    "Joins, messages and activity, day by day.",
                ),
            ],
        },
        Group {
            title: t("Expression").into_owned(),
            entries: vec![
                e(
                    "emoji",
                    L::FaceSlightlySmiling,
                    t("Emoji").into(),
                    "The server's own emoji.",
                ),
                e(
                    "soundboard",
                    L::Music,
                    t("Soundboard").into(),
                    "Short sounds members upload and play in voice calls.",
                ),
                e(
                    "server-tag",
                    L::IdCardLanyard,
                    t("Server tag").into(),
                    "A short tag members can wear after their name.",
                ),
                e(
                    "stickers",
                    L::Sticker,
                    t("Stickers").into(),
                    "Pictures members send on their own.",
                ),
            ],
        },
        Group {
            title: t_ctx("settings-group", "People").into_owned(),
            entries: vec![
                e(
                    "members",
                    L::Users,
                    t("Members").into(),
                    "Search, change roles, time out, kick or ban, and see who is banned.",
                ),
                e(
                    "roles",
                    L::Key,
                    t("Roles").into(),
                    "Groups of members and what they may do.",
                ),
            ],
        },
        Group {
            title: t("Joining").into_owned(),
            entries: vec![
                e(
                    "invites",
                    L::Link,
                    t("Invites").into(),
                    "Your own short link, and every invite.",
                ),
                e(
                    "joining",
                    L::LogIn,
                    t("Access").into(),
                    "Who can get in, what they need before they can talk, the rules they accept and how they are welcomed.",
                ),
                e(
                    "discovery",
                    L::Compass,
                    t("Discovery").into(),
                    "Whether people can find the server in Discover.",
                ),
            ],
        },
        Group {
            title: t_ctx("server-settings", "Safety").into_owned(),
            entries: vec![
                e(
                    "safety",
                    L::OctagonAlert,
                    t("Protection").into(),
                    "Pause the server during a raid, and filters that stop spam, bad words and unwanted links.",
                ),
                e(
                    "log",
                    L::RotateCcw,
                    t("Audit log").into(),
                    "Who changed what, and when.",
                ),
            ],
        },
        Group {
            title: t_ctx("settings-group", "More").into_owned(),
            entries: vec![e("apps", L::Bot, t("Apps").into(), "Bots and webhooks.")],
        },
    ]
}

/// `ServerSettings.tsx` `title()` for sub-pages the sidebar does not list
/// (`roles/<id>`, `roles/default`, `joining/requests`, `apps/bot/<id>`,
/// `channel/<id>/<page>`). `None`: the sidebar entry's own title.
pub fn title(s: &AppState, server: &str, page: &str) -> Option<String> {
    let page = resolve(page);
    if page == "roles/default" {
        return Some(t("Everyone").into_owned());
    }
    if let Some(role) = page.strip_prefix("roles/") {
        return Some(
            s.store
                .servers
                .get(server)
                .and_then(|sv| sv.roles.get(role))
                .map(|r| r.name.clone())
                .unwrap_or_default(),
        );
    }
    if page == "applications/new" {
        return Some(t("New form").into_owned());
    }
    if page.starts_with("applications/") {
        // the form's own title comes from the applications store: [`form_title`]
        return Some(t("Form").into_owned());
    }
    if page == "joining/requests" {
        return Some(t("Join requests").into_owned());
    }
    if page == "apps/assistant" && assistant::service().is_some() {
        return Some(t("Zrzur Assistant").into_owned());
    }
    if let Some(bot) = page.strip_prefix("apps/bot/") {
        return Some(
            s.store
                .user(bot)
                .map(|u| u.display_name.clone().unwrap_or_else(|| u.username.clone()))
                .unwrap_or_else(|| t("App").into_owned()),
        );
    }
    if let Some(rest) = page.strip_prefix("channel/") {
        let mut it = rest.splitn(2, '/');
        let (channel, sub) = (
            it.next().unwrap_or_default(),
            it.next().unwrap_or("overview"),
        );
        return channel::title(s, channel, sub);
    }
    None
}

/// The title of `applications/<form>`: the form's own, once loaded.
pub fn form_title(cx: &gpui::App, server: &str, page: &str) -> Option<String> {
    let form = resolve(page)
        .strip_prefix("applications/")
        .filter(|f| *f != "new")?
        .to_owned();
    crate::ui::pages::applications::form_title(cx, server, &form).filter(|t| !t.is_empty())
}

/// `ServerSettings.tsx` `render()`: the page's view.
pub fn page(
    state: Entity<AppState>,
    server: String,
    page: String,
    window: &mut Window,
    cx: &mut gpui::App,
) -> AnyView {
    let page = resolve(&page);
    if page == "roles/default" {
        return cx
            .new(|cx| role_editor::EveryoneRoleEditor::new(state, server, window, cx))
            .into();
    }
    if let Some(role) = page.strip_prefix("roles/") {
        let role = role.to_owned();
        return cx
            .new(|cx| role_editor::ServerRoleEditor::new(state, server, role, window, cx))
            .into();
    }
    if let Some(bot) = page.strip_prefix("apps/bot/") {
        let bot = bot.to_owned();
        return cx
            .new(|cx| app_page::ServerAppPage::new(state, server, bot, window, cx))
            .into();
    }
    if let Some(form) = page.strip_prefix("applications/") {
        let form = form.to_owned();
        return cx
            .new(|cx| applications_form::ApplicationFormPage::new(state, server, form, window, cx))
            .into();
    }
    if let Some(rest) = page.strip_prefix("channel/") {
        let mut it = rest.splitn(2, '/');
        let (ch, sub) = (
            it.next().unwrap_or_default().to_owned(),
            it.next().unwrap_or("overview").to_owned(),
        );
        return channel::page(state, ch, sub, window, cx);
    }
    match page.as_str() {
        "roles" => cx
            .new(|cx| roles::RolesPage::new(state, server, window, cx))
            .into(),
        "members" => cx
            .new(|cx| members::MembersPage::new(state, server, window, cx))
            .into(),
        "invites" => cx
            .new(|cx| invites::InvitesPage::new(state, server, window, cx))
            .into(),
        "emoji" => cx
            .new(|cx| emoji::EmojiPage::new(state, server, window, cx))
            .into(),
        "stickers" => cx
            .new(|cx| stickers::StickersPage::new(state, server, window, cx))
            .into(),
        "soundboard" => cx
            .new(|cx| soundboard::SoundboardPage::new(state, server, window, cx))
            .into(),
        "server-tag" => cx
            .new(|cx| server_tag::ServerTagPage::new(state, server, window, cx))
            .into(),
        "channels" => cx
            .new(|cx| channels::ChannelsPage::new(state, server, window, cx))
            .into(),
        "features" => cx
            .new(|cx| features::FeaturesPage::new(state, server, window, cx))
            .into(),
        "joining" | "joining/requests" | "discovery" | "insights" => cx
            .new(|cx| joining::JoiningPage::new(state, server, page.clone(), window, cx))
            .into(),
        "safety" => cx
            .new(|cx| safety::SafetyPage::new(state, server, window, cx))
            .into(),
        "log" => cx
            .new(|cx| audit::AuditLogPage::new(state, server, window, cx))
            .into(),
        "tickets" => cx
            .new(|cx| tickets::TicketsPage::new(state, server, window, cx))
            .into(),
        "tournaments" => cx
            .new(|cx| tournaments::TournamentsPage::new(state, server, window, cx))
            .into(),
        "applications" => cx
            .new(|cx| applications::ApplicationsPage::new(state, server, window, cx))
            .into(),
        "wings" => cx
            .new(|cx| wings::WingsPage::new(state, server, window, cx))
            .into(),
        // (lane dmove) Server settings › Discord
        "discord" => cx
            .new(|cx| {
                crate::ui::discord_move::settings::DiscordSettingsPage::new(
                    state, server, window, cx,
                )
            })
            .into(),
        "lobby" => cx
            .new(|cx| lobby::LobbyPage::new(state, server, window, cx))
            .into(),
        // (lane setx) the Assistant, when its service is set up
        "apps/assistant" if assistant::service().is_some() => cx
            .new(|cx| assistant::AssistantPage::new(state, server, window, cx))
            .into(),
        // other `apps/` sub-pages: the list stands in
        p if p == "apps" || p.starts_with("apps/") => cx
            .new(|cx| apps::AppsPage::new(state, server, window, cx))
            .into(),
        _ => cx
            .new(|cx| overview::OverviewPage::new(state, server, window, cx))
            .into(),
    }
}

/// `LimitHint` inside Server Settings ("Up to 5" and, below the top level,
/// the lock): its lock opens this server's Wings page (`navigate("wings")`).
pub fn wings_limit_hint(
    state: &gpui::Entity<crate::state::AppState>,
    server: &str,
    key: &str,
    only_raised: bool,
    cx: &mut gpui::App,
) -> Option<gpui::AnyElement> {
    let perks = crate::ui::pages::perks::server_perks(state, server, cx);
    let (max, raised) = perks.limit_of(key);
    if only_raised && !raised {
        return None;
    }
    let (st, sv) = (state.clone(), server.to_owned());
    let open: std::rc::Rc<dyn Fn(&mut gpui::Window, &mut gpui::App)> =
        std::rc::Rc::new(move |_, cx| {
            let sv = sv.clone();
            st.update(cx, |s, cx| {
                s.open_settings(
                    crate::state::SettingsTarget::Server {
                        server: sv,
                        page: "wings".into(),
                    },
                    cx,
                )
            })
        });
    crate::ui::pages::perks::limit_hint(state, max, raised, Some(server.to_owned()), Some(open))
}

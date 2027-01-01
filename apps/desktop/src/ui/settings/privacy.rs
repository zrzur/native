//! Privacy & safety → Privacy, Ignored and My data, ported from the web's
//! `settings/user/Privacy.tsx` (`PrivacySettings`, `MediaRow`),
//! `user/IgnoredUsers.tsx` and `user/myData/MyData.tsx`. Privacy reads and
//! changes `/users/@me/privacy` as the web does.

#[allow(unused_imports)]
use crate::ui::kit::select::{SelectItem, SelectMenu}; // (lane controls) the app's one select
use gpui::prelude::FluentBuilder as _;
use gpui::{
    Context, Entity, IntoElement, ParentElement, Render, SharedString,
    StatefulInteractiveElement as _, Styled, Window,
};
use gpui_kit_assets::IconName as L;
use serde_json::{Value, json};
use zrzur_i18n::t;

use super::parts::{self, Variant, row, row_button, section, select, toggle, untitled};
use crate::state::AppState;
use crate::ui::{api_call, colors};

pub struct PrivacyPage {
    state: Entity<AppState>,
    tab: String,
    privacy: Option<Value>,
    unavailable: bool,
    /// (lane gaps) `MyData`: the export info, whether it failed to load,
    /// when it was loaded (the wait counts down locally), a call running
    data: Option<Value>,
    data_failed: bool,
    data_loading: bool,
    data_at: std::time::Instant,
    busy: bool,
    _timer: Option<gpui::Task<()>>,
}

impl PrivacyPage {
    pub fn new(state: Entity<AppState>, tab: String, cx: &mut Context<Self>) -> Self {
        if tab == "privacy" {
            api_call(
                &state,
                cx,
                |api| async move { api.privacy_get().await },
                |this: &mut Self, r, cx| {
                    match r {
                        Ok(v) => this.privacy = Some(v),
                        Err(_) => this.unavailable = true,
                    }
                    cx.notify();
                },
            );
        }
        let mut this = Self {
            state,
            tab,
            privacy: None,
            unavailable: false,
            data: None,
            data_failed: false,
            data_loading: false,
            data_at: std::time::Instant::now(),
            busy: false,
            _timer: None,
        };
        if this.tab == "ignored" {
            // (lane gaps) `IgnoredUsers`: the list, and the people not met yet
            crate::ui::menus::prefs::ensure(&this.state, cx);
            let prefs = crate::ui::menus::prefs::entity(cx);
            cx.observe(&prefs, |this: &mut Self, _, cx| {
                this.fetch_unknown(cx);
                cx.notify();
            })
            .detach();
            this.fetch_unknown(cx);
            cx.observe(&this.state, |_, _, cx| cx.notify()).detach();
        }
        if this.tab == "my-data" {
            this.load_data(cx);
            // counts the wait down without asking the server again; asks
            // again while the copy is being prepared
            this._timer = Some(cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor()
                        .timer(std::time::Duration::from_secs(5))
                        .await;
                    let alive = this
                        .update(cx, |this, cx| {
                            if data_status(this.data.as_ref()) == "pending" {
                                this.load_data(cx);
                            }
                            cx.notify();
                        })
                        .is_ok();
                    if !alive {
                        break;
                    }
                }
            }));
        }
        this
    }

    /// `fetchDataExport`; a server that can't answer shows the page without
    /// the status instead of breaking it.
    fn load_data(&mut self, cx: &mut Context<Self>) {
        self.data_loading = true;
        api_call(
            &self.state,
            cx,
            |api| async move { api.data_export_info().await },
            |this: &mut Self, r, cx| {
                this.data_loading = false;
                match r {
                    Ok(v) => {
                        this.data = Some(v);
                        this.data_failed = false;
                        this.data_at = std::time::Instant::now();
                    }
                    Err(_) => {
                        this.data = None;
                        this.data_failed = true;
                    }
                }
                cx.notify();
            },
        );
    }

    /// Seconds left of the wait, counted down locally.
    fn seconds_left(&self) -> i64 {
        let wait = self
            .data
            .as_ref()
            .and_then(|v| v.get("next_request_in_seconds"))
            .and_then(|v| v.as_i64())
            .unwrap_or(0);
        (wait - self.data_at.elapsed().as_secs() as i64).max(0)
    }

    /// `request`: a fresh confirmation (password or two-factor code), then
    /// `requestDataExport`.
    fn request_copy(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let page = cx.entity().downgrade();
        let st = self.state.clone();
        crate::ui::modals::account::open_mfa_flow(
            window,
            cx,
            &self.state,
            move |ticket, _window, cx| {
                let Some(ticket) = ticket else { return };
                let Some(page) = page.upgrade() else { return };
                page.update(cx, |this, cx| {
                    this.busy = true;
                    cx.notify();
                    api_call(
                        &st,
                        cx,
                        move |api| async move { api.request_data_export(&ticket).await },
                        |this: &mut Self, r, cx| {
                            this.busy = false;
                            match r {
                                Ok(v) => {
                                    this.data = Some(v);
                                    this.data_at = std::time::Instant::now();
                                    crate::ui::kit::snackbar::Snackbars::show(
                                        crate::ui::kit::snackbar::SnackbarItem::new(
                                            t("We're preparing your copy.").into_owned(),
                                        ),
                                        cx,
                                    );
                                }
                                Err(e) => {
                                    this.state.update(cx, |s, cx| s.show_error(e, cx));
                                    this.load_data(cx);
                                }
                            }
                            cx.notify();
                        },
                    );
                });
            },
        );
    }

    /// `download`: the ZIP as the signed-in person, saved where the person
    /// chooses (`zrzur-data.zip`).
    fn download(&mut self, cx: &mut Context<Self>) {
        self.busy = true;
        cx.notify();
        api_call(
            &self.state,
            cx,
            |api| async move { api.data_export_download().await },
            |this: &mut Self, r, cx| {
                this.busy = false;
                match r {
                    Ok(bytes) => {
                        let dir = dirs::download_dir()
                            .or_else(dirs::home_dir)
                            .unwrap_or_default();
                        let rx = cx.prompt_for_new_path(&dir, Some("zrzur-data.zip"));
                        cx.background_executor()
                            .spawn(async move {
                                if let Ok(Ok(Some(path))) = rx.await {
                                    let _ = std::fs::write(path, bytes);
                                }
                            })
                            .detach();
                    }
                    Err(_) => {
                        // plain words; the technical status code helps nobody here
                        crate::ui::kit::snackbar::Snackbars::show(
                            crate::ui::kit::snackbar::SnackbarItem::new(
                                t("We couldn't download your copy. Please try again.").into_owned(),
                            ),
                            cx,
                        );
                        this.load_data(cx);
                    }
                }
                cx.notify();
            },
        );
    }

    /// `IgnoredUsers`: people not met in this session yet are fetched for
    /// their name and face.
    fn fetch_unknown(&mut self, cx: &mut Context<Self>) {
        // (lane people) the shared queue asks once, in a batch; the page
        // redraws when the app state learns them
        for id in ignored_ids(cx) {
            if self.state.read(cx).store.user(&id).is_none() {
                crate::ui::people::want(&id);
            }
        }
    }

    /// `IgnoredUsers`: each person with "Stop ignoring"; the empty line
    /// otherwise.
    fn ignored_tab(&mut self, cx: &mut Context<Self>) -> gpui::Div {
        let p = colors(cx);
        let ids = ignored_ids(cx);
        let mut sec = section(t("Ignored"))
            .description(t("You get no notifications, pings or calls from people you ignore, and their messages stay folded. They are not told and can still message you."));
        if ids.is_empty() {
            sec = sec.row(row("ignored-empty", t("You are not ignoring anyone.")).icon(L::EyeOff));
        }
        for id in ids {
            let s = self.state.read(cx);
            // (lane people) never the id: the name from any source, a
            // remembered one, "Loading…" or "Unknown user"
            let name = crate::ui::people::name(s, &id, None);
            let face = crate::ui::avatar::avatar(
                crate::ui::avatar::user_avatar(s, &id, None),
                32.,
                &p,
                None,
            );
            let mut r = row(SharedString::from(format!("ignored:{id}")), name)
                .icon_el(face)
                .person(crate::ui::people::profile_click(&self.state, &id, None));
            if let Some(u) = crate::ui::people::username(s, &id) {
                r = r.description(format!("@{u}"));
            }
            let (st, who) = (self.state.clone(), id.clone());
            r = r.control(
                row_button(
                    &p,
                    SharedString::from(format!("stop-ignoring:{id}")),
                    t("Stop ignoring"),
                    Variant::Tonal,
                )
                .on_click(move |_, _, cx| crate::ui::menus::prefs::toggle_ignore(&st, &who, cx)),
            );
            sec = sec.row(r);
        }
        parts::page().child(sec.render(&p))
    }

    /// `MyData`
    fn data_tab(&mut self, cx: &mut Context<Self>) -> gpui::Div {
        let p = colors(cx);
        let status = data_status(self.data.as_ref());
        let left = self.seconds_left();
        let contact = self
            .data
            .as_ref()
            .and_then(|v| v.get("contact_email"))
            .and_then(|v| v.as_str())
            .unwrap_or("privacy@zrzur.com")
            .to_owned();
        let description = if status == "pending" {
            t("Your copy is being prepared. This page updates by itself.").into_owned()
        } else if self.data.is_some() && left > 0 {
            // `waitParts`: whole hours and minutes left
            let total = (left + 59) / 60;
            crate::ui::tf(
                "You can ask again in {0} h {1} min.",
                &[
                    crate::ui::arg((total / 60).to_string()),
                    crate::ui::arg((total % 60).to_string()),
                ],
            )
        } else {
            t("A ZIP file you download here. An e-mail tells you when it is ready; it is kept for 7 days. Once every 24 hours.").into_owned()
        };
        let requestable = self.data.is_some()
            && status != "pending"
            && left == 0
            && !self.busy
            && !self.data_loading;
        let page = cx.entity().downgrade();
        let mut sec = untitled().row(
            row("data-copy", t("A copy of your data"))
                .icon(L::Download)
                .description(description)
                .control(
                    row_button(&p, "data-request", t("Request a copy"), Variant::Filled)
                        .when(!requestable, |d| d.opacity(0.5))
                        .when(requestable, |d| {
                            d.on_click(move |_, window, cx| {
                                let _ = page.update(cx, |this, cx| this.request_copy(window, cx));
                            })
                        }),
                ),
        );
        if self.data_failed {
            let page = cx.entity().downgrade();
            sec = sec.row(
                row("data-failed", t("This page couldn't load"))
                    .icon(L::TriangleAlert)
                    .description(t("Check your connection and try again."))
                    .control(
                        row_button(&p, "data-retry", t("Try again"), Variant::Outlined).on_click(
                            move |_, _, cx| {
                                let _ = page.update(cx, |this, cx| this.load_data(cx));
                            },
                        ),
                    ),
            );
        }
        if status == "failed" {
            sec = sec.row(
                row("data-error", t("It didn't work"))
                    .icon(L::TriangleAlert)
                    .description(crate::ui::tf("We couldn't prepare your copy. Ask again, or write to {0} and we will answer within one month.", &[crate::ui::arg(contact.clone())])),
            );
        }
        if status == "ready" {
            let until = self
                .data
                .as_ref()
                .and_then(|v| v.get("expires_at"))
                .and_then(|v| v.as_str())
                .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
                .map(|d| {
                    crate::ui::time::timestamp(
                        d.timestamp(),
                        zrzur_markdown::TimestampStyle::ShortDateTime,
                    )
                })
                .unwrap_or_default();
            let mut text = String::new();
            for n in zrzur_i18n::parse_rich(&t("Available until <0/>. Then the file is deleted.")) {
                match n {
                    zrzur_i18n::RichNode::Text(s) => text.push_str(&s),
                    zrzur_i18n::RichNode::Element { .. } => text.push_str(&until),
                }
            }
            let page = cx.entity().downgrade();
            let busy = self.busy;
            sec = sec
                .row(
                    row("data-ready", t("Your copy is ready"))
                        .icon(L::Download)
                        .description(text)
                        .control(
                            row_button(&p, "data-download", t("Download"), Variant::Outlined)
                                .when(busy, |d| d.opacity(0.5))
                                .when(!busy, |d| {
                                    d.on_click(move |_, _, cx| {
                                        let _ = page.update(cx, |this, cx| this.download(cx));
                                    })
                                }),
                        ),
                )
                .child(
                    parts::hrow()
                        .px(gpui::px(16.))
                        .pb(gpui::px(12.))
                        .child(parts::status(&p, t("Ready"), Some(p.success))),
                );
        }
        sec = sec.row(
            row("data-many", t("If you sent a lot of messages"))
                .icon(L::Info)
                .description(crate::ui::tf("The file holds the newest 50,000 messages you sent. For the rest, write to {0}; we answer within one month.", &[crate::ui::arg(contact)])),
        );
        parts::page().child(sec.render(&p))
    }

    fn change(&mut self, update: Value, cx: &mut Context<Self>) {
        let Some(before) = self.privacy.clone() else {
            return;
        };
        let mut next = before.clone();
        if let (Some(n), Some(u)) = (next.as_object_mut(), update.as_object()) {
            for (k, v) in u {
                n.insert(k.clone(), v.clone());
            }
        }
        self.privacy = Some(next);
        cx.notify();
        api_call(
            &self.state,
            cx,
            move |api| async move { api.privacy_edit(update.clone()).await },
            move |this: &mut Self, r, cx| {
                match r {
                    Ok(v) => this.privacy = Some(v),
                    Err(_) => this.privacy = Some(before),
                }
                cx.notify();
            },
        );
    }

    fn get(&self, key: &str, default: &str) -> String {
        self.privacy
            .as_ref()
            .and_then(|p| p.get(key))
            .and_then(|v| v.as_str())
            .unwrap_or(default)
            .to_owned()
    }

    fn flag(&self, key: &str) -> bool {
        self.privacy
            .as_ref()
            .and_then(|p| p.get(key))
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
    }

    /// A menu of choices that saves `key` (the web's `FloatingSelect` with
    /// `MenuItem`s).
    fn choice(
        &self,
        id: &'static str,
        key: &'static str,
        default: &str,
        options: Vec<(&'static str, String)>,
        width: f32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = colors(cx);
        let current = self.get(key, default);
        let shown = options
            .iter()
            .find(|(v, _)| *v == current)
            .map(|(_, l)| l.clone())
            .unwrap_or_default();
        let page = cx.entity();
        select(&p, id, shown, width, move |mut menu, _, _| {
            for (value, label) in options.clone() {
                let page = page.clone();
                menu = menu.item(SelectItem::new(label).checked(value == current).on_click(
                    move |_, _, cx| {
                        page.update(cx, |this, cx| this.change(json!({ key: value }), cx))
                    },
                ));
            }
            menu
        })
    }

    fn media(
        &self,
        id: &'static str,
        which: &'static str,
        default: &str,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let p = colors(cx);
        let filter = self
            .privacy
            .as_ref()
            .and_then(|v| v.get("media_filter"))
            .cloned()
            .unwrap_or(json!({}));
        let current = filter
            .get(which)
            .and_then(|v| v.as_str())
            .unwrap_or(default)
            .to_owned();
        let options: Vec<(&'static str, String)> = vec![
            ("Show", t("Show").into()),
            ("Blur", t("Blur").into()),
            ("Hide", t("Hide").into()),
        ];
        let shown = options
            .iter()
            .find(|(v, _)| *v == current)
            .map(|(_, l)| l.clone())
            .unwrap_or_default();
        let page = cx.entity();
        select(&p, id, shown, 280., move |mut menu, _, _| {
            for (value, label) in options.clone() {
                let page = page.clone();
                let filter = filter.clone();
                menu = menu.item(SelectItem::new(label).checked(value == current).on_click(
                    move |_, _, cx| {
                        let mut f = filter.clone();
                        if let Some(o) = f.as_object_mut() {
                            o.insert(which.into(), json!(value));
                        }
                        page.update(cx, |this, cx| this.change(json!({ "media_filter": f }), cx))
                    },
                ));
            }
            menu
        })
    }

    fn privacy_tab(&mut self, cx: &mut Context<Self>) -> gpui::Div {
        let p = colors(cx);
        let locked = self.flag("private_account");
        let set_by = |d: &str| {
            if locked {
                t("Set by your private account.").into_owned()
            } else {
                t(d).into_owned()
            }
        };
        let page = cx.entity();
        let page2 = cx.entity();
        let private = self.flag("private_account");
        let requests_on = !self.flag("message_requests_off");
        let activity = if self.flag("share_activity") {
            t("Shared with friends and server members.")
        } else {
            t("Not shared.")
        };
        let audience = || -> Vec<(&'static str, String)> {
            vec![
                ("Mutual", t("Friends and server members").into()),
                ("Friends", t("Friends only").into()),
                ("Nobody", t("Nobody").into()),
            ]
        };

        let top = untitled()
            .description(if self.unavailable { t("These settings aren't available right now.").into_owned() } else { String::new() })
            .row(
                row("pv-private", t("Private account"))
                    .icon(L::Lock)
                    .description(t("Only friends see your profile, badges, look, online status and activity. Others see your name and picture only."))
                    .control(toggle(&p, "pv-private-t", private, move |on, _, cx| page.update(cx, |this, cx| this.change(json!({ "private_account": on }), cx)))),
            );
        let reach = section(t("Who can reach you"))
            .row(
                row("pv-dm", t("Direct messages"))
                    .icon(L::MessageCircle)
                    .description(set_by("Anyone you write to first can always reply."))
                    .text_width(424.)
                    .control(self.choice(
                        "pv-dm-s",
                        "direct_messages",
                        "Mutual",
                        vec![
                            ("Everyone", t("Everyone").into()),
                            ("Mutual", t("Friends and server members").into()),
                            ("Friends", t("Friends only").into()),
                        ],
                        280.,
                        cx,
                    )),
            )
            .row(
                row("pv-requests", t("Message requests"))
                    .icon(L::Inbox)
                    .description(set_by("First messages from non-friends wait for your OK."))
                    .control(toggle(
                        &p,
                        "pv-requests-t",
                        requests_on,
                        move |on, _, cx| {
                            page2.update(cx, |this, cx| {
                                this.change(json!({ "message_requests_off": !on }), cx)
                            })
                        },
                    )),
            )
            .row(
                row("pv-friends", t("Friend requests"))
                    .icon(L::UserPlus)
                    .text_width(424.)
                    .control(self.choice(
                        "pv-friends-s",
                        "friend_requests",
                        "Everyone",
                        vec![
                            ("Everyone", t("Everyone").into()),
                            ("Mutual", t("Server and group members").into()),
                            ("Nobody", t("Nobody").into()),
                        ],
                        280.,
                        cx,
                    )),
            )
            .row(
                row("pv-groups", t("Group chats"))
                    .icon(L::UsersRound)
                    .text_width(424.)
                    .control(self.choice(
                        "pv-groups-s",
                        "group_invites",
                        "Friends",
                        vec![
                            ("Everyone", t("Everyone").into()),
                            ("Friends", t("Friends only").into()),
                            ("Nobody", t("Nobody").into()),
                        ],
                        280.,
                        cx,
                    )),
            );
        let games = section(t("Games")).row(
            row("pv-join", t("Join requests"))
                .icon(L::Gamepad2)
                .description(t("Who can ask to join the game you are playing, when the game allows it. You say yes or no each time."))
                .text_width(424.)
                .control(self.choice(
                    "pv-join-s",
                    "join_requests",
                    "Nobody",
                    vec![("Nobody", t("Off").into()), ("Friends", t("Friends only").into()), ("Mutual", t("Friends and server members").into())],
                    280.,
                    cx,
                )),
        );
        let see = section(t("Who can see you"))
            .row(
                row("pv-profile", t("Profile"))
                    .icon(L::CircleUser)
                    .description(set_by("About, banner, links and sections."))
                    .text_width(424.)
                    .control(self.choice(
                        "pv-profile-s",
                        "profile",
                        "Mutual",
                        audience(),
                        280.,
                        cx,
                    )),
            )
            .row(
                row("pv-mutuals", t("What you have in common"))
                    .icon(L::Users)
                    .description(set_by("Shared friends, servers and groups."))
                    .text_width(424.)
                    .control(self.choice(
                        "pv-mutuals-s",
                        "mutuals",
                        "Mutual",
                        audience(),
                        280.,
                        cx,
                    )),
            )
            .row({
                let st = self.state.clone();
                row("pv-activity", t("Activity"))
                    .icon(L::Activity)
                    .description(activity)
                    .navigational()
                    .on_click(move |_, cx| {
                        st.update(cx, |s, cx| {
                            s.open_settings(
                                crate::state::SettingsTarget::User("activity".into()),
                                cx,
                            )
                        })
                    })
            })
            .row(
                row("pv-online", t("Online status"))
                    .icon(L::CircleDot)
                    .description(set_by("To look offline, set your status to Invisible.")),
            );
        // (privacy lane) as the web: only when the instance runs media safety
        // and the account has a filter (`mediaSafetyOn && media_filter`), and
        // the words say what this app does (ui/messages/shield.rs): under 18
        // pictures are covered; the native app has no on-device check yet, so
        // for adults the section is not offered here (no false promise).
        let safety_on = self
            .state
            .read(cx)
            .config
            .as_ref()
            .is_some_and(|c| c.feature("media_safety"))
            && self
                .privacy
                .as_ref()
                .is_some_and(|v| v.get("media_filter").is_some());
        let young = crate::ui::gates::mature_access(cx) == crate::ui::gates::Mature::Minor;
        let show_media = safety_on && young;
        let media = section(t("Sensitive media"))
            .description(t(
                "Under 18, flagged pictures are always blurred or hidden.",
            ))
            .row(
                row("pv-m-friends", t("Direct messages from friends"))
                    .icon(L::Users)
                    .text_width(424.)
                    .control(self.media("pv-m-friends-s", "friends", "Show", cx)),
            )
            .row(
                row("pv-m-others", t("Direct messages from others"))
                    .icon(L::User)
                    .text_width(424.)
                    .control(self.media("pv-m-others-s", "others", "Blur", cx)),
            )
            .row(
                row("pv-m-servers", t("Servers"))
                    .icon(L::Hash)
                    .text_width(424.)
                    .control(self.media("pv-m-servers-s", "servers", "Blur", cx)),
            );
        // (web players) the web's "Media from other sites": players load in
        // the message (WebView2, ui/web_player) after a press, or at once
        // with this switch or for a site allowed before. Only where players
        // can play here (elsewhere a press opens the browser).
        let always = crate::ui::web_player::always_load();
        let mut players = section(t("Media from other sites")).row(
            row(
                "pv-players",
                t("Always load media players from other sites"),
            )
            .icon(L::Play)
            .description(t(
                "Players load right away, and their sites see your IP address.",
            ))
            .control(toggle(&p, "pv-players-t", always, |on, _, cx| {
                crate::ui::web_player::set_always_load(on);
                cx.refresh_windows();
            })),
        );
        let allowed = crate::ui::web_player::allowed_players();
        if !allowed.is_empty() {
            let names = allowed
                .iter()
                .map(|k| crate::ui::web_player::provider(k).0)
                .collect::<Vec<_>>()
                .join(" · ");
            players = players.row(
                row("pv-players-allowed", t("Sites you allowed"))
                    .icon(L::Shield)
                    .description(names)
                    .control(
                        row_button(&p, "pv-players-forget", t("Forget"), Variant::Outlined)
                            .on_click(|_, _, cx| {
                                crate::ui::web_player::forget_players();
                                cx.refresh_windows();
                            }),
                    ),
            );
        }
        let show_players = crate::ui::web_player::supported();

        parts::page()
            .child(top.render(&p))
            .child(reach.render(&p))
            .child(games.render(&p))
            .child(see.render(&p))
            .when(show_media, |d| d.child(media.render(&p)))
            .when(show_players, |d| d.child(players.render(&p)))
    }
}

impl Render for PrivacyPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        match self.tab.as_str() {
            // `IgnoredUsers`
            "ignored" => self.ignored_tab(cx),
            // `MyData`
            "my-data" => self.data_tab(cx),
            _ => self.privacy_tab(cx),
        }
    }
}

/// (lane gaps) `DataExportStatus`: "none", "pending", "ready" or "failed".
fn data_status(v: Option<&Value>) -> &str {
    v.and_then(|v| v.get("status"))
        .and_then(|s| s.as_str())
        .unwrap_or("none")
}

/// (lane gaps) `ignoredUsers()`, oldest first.
fn ignored_ids(cx: &gpui::App) -> Vec<String> {
    crate::ui::menus::prefs::get(cx)
        .map(|p| p.ignored_order())
        .unwrap_or_default()
}

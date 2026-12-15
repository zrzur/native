//! Privacy & safety → Privacy, Ignored and My data, ported from the web's
//! `settings/user/Privacy.tsx` (`PrivacySettings`, `MediaRow`),
//! `user/IgnoredUsers.tsx` and `user/myData/MyData.tsx`. Privacy reads and
//! changes `/users/@me/privacy` as the web does.

use gpui::prelude::FluentBuilder as _;
use gpui::{Context, Entity, IntoElement, ParentElement, Render, SharedString, Styled, Window};
use gpui_component::menu::PopupMenuItem;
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
}

impl PrivacyPage {
    pub fn new(state: Entity<AppState>, tab: String, cx: &mut Context<Self>) -> Self {
        if tab == "privacy" {
            api_call(&state, cx, |api| async move { api.get::<Value>("/users/@me/privacy").await }, |this: &mut Self, r, cx| {
                match r {
                    Ok(v) => this.privacy = Some(v),
                    Err(_) => this.unavailable = true,
                }
                cx.notify();
            });
        }
        Self { state, tab, privacy: None, unavailable: false }
    }

    fn change(&mut self, update: Value, cx: &mut Context<Self>) {
        let Some(before) = self.privacy.clone() else { return };
        let mut next = before.clone();
        if let (Some(n), Some(u)) = (next.as_object_mut(), update.as_object()) {
            for (k, v) in u {
                n.insert(k.clone(), v.clone());
            }
        }
        self.privacy = Some(next);
        cx.notify();
        api_call(&self.state, cx, move |api| async move { api.patch::<Value>("/users/@me/privacy", &update).await }, move |this: &mut Self, r, cx| {
            match r {
                Ok(v) => this.privacy = Some(v),
                Err(_) => this.privacy = Some(before),
            }
            cx.notify();
        });
    }

    fn get(&self, key: &str, default: &str) -> String {
        self.privacy.as_ref().and_then(|p| p.get(key)).and_then(|v| v.as_str()).unwrap_or(default).to_owned()
    }

    fn flag(&self, key: &str) -> bool {
        self.privacy.as_ref().and_then(|p| p.get(key)).and_then(|v| v.as_bool()).unwrap_or(false)
    }

    /// A menu of choices that saves `key` (the web's `FloatingSelect` with
    /// `MenuItem`s).
    fn choice(&self, id: &'static str, key: &'static str, default: &str, options: Vec<(&'static str, String)>, width: f32, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let current = self.get(key, default);
        let shown = options.iter().find(|(v, _)| *v == current).map(|(_, l)| l.clone()).unwrap_or_default();
        let page = cx.entity();
        select(&p, id, shown, width, move |mut menu, _, _| {
            for (value, label) in options.clone() {
                let page = page.clone();
                menu = menu.item(
                    PopupMenuItem::new(label)
                        .checked(value == current)
                        .on_click(move |_, _, cx| page.update(cx, |this, cx| this.change(json!({ key: value }), cx))),
                );
            }
            menu
        })
    }

    fn media(&self, id: &'static str, which: &'static str, default: &str, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let filter = self.privacy.as_ref().and_then(|v| v.get("media_filter")).cloned().unwrap_or(json!({}));
        let current = filter.get(which).and_then(|v| v.as_str()).unwrap_or(default).to_owned();
        let options: Vec<(&'static str, String)> = vec![("Show", t("Show").into()), ("Blur", t("Blur").into()), ("Hide", t("Hide").into())];
        let shown = options.iter().find(|(v, _)| *v == current).map(|(_, l)| l.clone()).unwrap_or_default();
        let page = cx.entity();
        select(&p, id, shown, 280., move |mut menu, _, _| {
            for (value, label) in options.clone() {
                let page = page.clone();
                let filter = filter.clone();
                menu = menu.item(PopupMenuItem::new(label).checked(value == current).on_click(move |_, _, cx| {
                    let mut f = filter.clone();
                    if let Some(o) = f.as_object_mut() {
                        o.insert(which.into(), json!(value));
                    }
                    page.update(cx, |this, cx| this.change(json!({ "media_filter": f }), cx))
                }));
            }
            menu
        })
    }

    fn privacy_tab(&mut self, cx: &mut Context<Self>) -> gpui::Div {
        let p = colors(cx);
        let locked = self.flag("private_account");
        let set_by = |d: &str| if locked { t("Set by your private account.").into_owned() } else { t(d).into_owned() };
        let page = cx.entity();
        let page2 = cx.entity();
        let private = self.flag("private_account");
        let requests_on = !self.flag("message_requests_off");
        let activity = if self.flag("share_activity") { t("Shared with friends and server members.") } else { t("Not shared.") };
        let audience = || -> Vec<(&'static str, String)> {
            vec![("Mutual", t("Friends and server members").into()), ("Friends", t("Friends only").into()), ("Nobody", t("Nobody").into())]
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
                row("pv-dm", t("Direct messages")).icon(L::MessageCircle).description(set_by("Anyone you write to first can always reply.")).text_width(424.).control(
                    self.choice(
                        "pv-dm-s",
                        "direct_messages",
                        "Mutual",
                        vec![("Everyone", t("Everyone").into()), ("Mutual", t("Friends and server members").into()), ("Friends", t("Friends only").into())],
                        280.,
                        cx,
                    ),
                ),
            )
            .row(
                row("pv-requests", t("Message requests"))
                    .icon(L::Inbox)
                    .description(set_by("First messages from non-friends wait for your OK."))
                    .control(toggle(&p, "pv-requests-t", requests_on, move |on, _, cx| {
                        page2.update(cx, |this, cx| this.change(json!({ "message_requests_off": !on }), cx))
                    })),
            )
            .row(
                row("pv-friends", t("Friend requests")).icon(L::UserPlus).text_width(424.).control(self.choice(
                    "pv-friends-s",
                    "friend_requests",
                    "Everyone",
                    vec![("Everyone", t("Everyone").into()), ("Mutual", t("Server and group members").into()), ("Nobody", t("Nobody").into())],
                    280.,
                    cx,
                )),
            )
            .row(
                row("pv-groups", t("Group chats")).icon(L::UsersRound).text_width(424.).control(self.choice(
                    "pv-groups-s",
                    "group_invites",
                    "Friends",
                    vec![("Everyone", t("Everyone").into()), ("Friends", t("Friends only").into()), ("Nobody", t("Nobody").into())],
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
                    .control(self.choice("pv-profile-s", "profile", "Mutual", audience(), 280., cx)),
            )
            .row(
                row("pv-mutuals", t("What you have in common"))
                    .icon(L::Users)
                    .description(set_by("Shared friends, servers and groups."))
                    .text_width(424.)
                    .control(self.choice("pv-mutuals-s", "mutuals", "Mutual", audience(), 280., cx)),
            )
            .row({
                let st = self.state.clone();
                row("pv-activity", t("Activity")).icon(L::Activity).description(activity).navigational().on_click(move |_, cx| {
                    st.update(cx, |s, cx| s.open_settings(crate::state::SettingsTarget::User("activity".into()), cx))
                })
            })
            .row(row("pv-online", t("Online status")).icon(L::CircleDot).description(set_by("To look offline, set your status to Invisible.")));
        // (privacy lane) as the web: only when the instance runs media safety
        // and the account has a filter (`mediaSafetyOn && media_filter`), and
        // the words say what this app does (ui/messages/shield.rs): under 18
        // pictures are covered; the native app has no on-device check yet, so
        // for adults the section is not offered here (no false promise).
        let safety_on = self.state.read(cx).config.as_ref().is_some_and(|c| c.feature("media_safety"))
            && self.privacy.as_ref().is_some_and(|v| v.get("media_filter").is_some());
        let young = crate::ui::gates::mature_access(cx) == crate::ui::gates::Mature::Minor;
        let show_media = safety_on && young;
        let media = section(t("Sensitive media"))
            .description(t("Under 18, flagged pictures are always blurred or hidden."))
            .row(row("pv-m-friends", t("Direct messages from friends")).icon(L::Users).text_width(424.).control(self.media("pv-m-friends-s", "friends", "Show", cx)))
            .row(row("pv-m-others", t("Direct messages from others")).icon(L::User).text_width(424.).control(self.media("pv-m-others-s", "others", "Blur", cx)))
            .row(row("pv-m-servers", t("Servers")).icon(L::Hash).text_width(424.).control(self.media("pv-m-servers-s", "servers", "Blur", cx)));
        // (privacy lane) the web's "Always load media players from other
        // sites" is not shown: the native app never loads a site's player
        // (a player is its picture through the proxy; a click opens the page
        // in the browser), so the switch would promise nothing.

        parts::page()
            .child(top.render(&p))
            .child(reach.render(&p))
            .child(games.render(&p))
            .child(see.render(&p))
            .when(show_media, |d| d.child(media.render(&p)))
    }
}

impl Render for PrivacyPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        match self.tab.as_str() {
            // `IgnoredUsers`
            "ignored" => parts::page().child(
                section(t("Ignored"))
                    .description(t("You get no notifications, pings or calls from people you ignore, and their messages stay folded. They are not told and can still message you."))
                    .row(row("ignored-none", t("You are not ignoring anyone.")).icon(L::BellOff))
                    .render(&p),
            ),
            // `MyData`
            "my-data" => parts::page().child(
                untitled()
                    .row(
                        row("data-copy", t("A copy of your data"))
                            .icon(L::FileArchive)
                            .description(t("A ZIP file you download here. An e-mail tells you when it is ready; it is kept for 7 days. Once every 24 hours."))
                            .control(row_button(&p, "data-request", t("Request a copy"), Variant::Filled)),
                    )
                    .row(
                        row("data-many", t("If you sent a lot of messages"))
                            .icon(L::MessagesSquare)
                            .description(crate::ui::tf("The file holds the newest 50,000 messages you sent. For the rest, write to {0}; we answer within one month.", &[crate::ui::arg("privacy@zrzur.com")])),
                    )
                    .render(&p),
            ),
            _ => self.privacy_tab(cx),
        }
    }
}

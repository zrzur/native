//! The tab "Activity" of a bot in the developer panel: where its activity
//! stands, the parts of it (each opens the card at its step), the proofs that
//! are missing, the review, and the way out.

use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, FontWeight, InteractiveElement as _,
    IntoElement, ParentElement as _, Render, SharedString, StatefulInteractiveElement as _,
    Styled as _, Window, div, px,
};
use gpui_component::v_flex;
use gpui_kit_assets::IconName as L;
use serde_json::Value;
use zrzur_core::models::Channel;
use zrzur_core::room_app::{self, RoomAppCard, RoomAppOwned, RoomAppState};
use zrzur_i18n::{t, t_args};

use super::editor::{self, Bot, age_word, step_word};
use super::proof::{self, OnOwned};
use super::rules::{Draft, Need, STEPS, Step, needs};
use super::{
    SIGN, call, cover, dot, made_by, people, permission_name, start, state_color, state_word, words,
};
use crate::state::AppState;
use crate::theme::Palette;
use crate::ui::activity::joined;
use crate::ui::colors;
use crate::ui::dir_text::{name_one, says};
use crate::ui::home_kit::js;
use crate::ui::kit::hrow;
use crate::ui::modals::frame::{self, Action, Frame};
use crate::ui::settings::parts::{self, Variant, row, section};

pub struct ActivityTab {
    state: Entity<AppState>,
    bot: Bot,
    /// `None`: on its way
    owned: Option<Option<RoomAppOwned>>,
    asked: bool,
    busy: bool,
    error: Option<String>,
    links: Entity<super::links::Links>,
}

/// Published, and its test version can be opened: that address is proved
fn has_test(o: &RoomAppOwned) -> bool {
    let host = |url: &str| {
        url::Url::parse(url)
            .ok()
            .and_then(|u| u.host_str().map(str::to_owned))
    };
    o.app.state == RoomAppState::Published
        && !o.app.stopped
        && o.app
            .test_target
            .as_deref()
            .and_then(host)
            .is_some_and(|h| !o.unproved_hosts.contains(&h))
}

fn bot_of(id: &str, bot: &Value, user: &Value) -> Bot {
    let link = |key: &str| js(bot, key).unwrap_or_default().to_owned();
    Bot {
        id: id.to_owned(),
        name: js(user, "display_name")
            .or_else(|| js(user, "username"))
            .unwrap_or("?")
            .to_owned(),
        terms: link("terms_of_service_url"),
        privacy: link("privacy_policy_url"),
        support: link("support_url"),
    }
}

impl ActivityTab {
    pub fn new(
        state: Entity<AppState>,
        id: &str,
        bot: &Value,
        user: &Value,
        cx: &mut Context<Self>,
    ) -> Self {
        // debug: `room-app-tab <what>`
        #[cfg(debug_assertions)]
        cx.subscribe(
            &state,
            |this: &mut Self, _, ev: &crate::state::StateEvent, cx| {
                if let crate::state::StateEvent::Dev(cmd) = ev
                    && cmd.name == "room-app-tab"
                {
                    this.dev(cmd.arg.trim(), cx);
                }
            },
        )
        .detach();
        let bot = bot_of(id, bot, user);
        let links = cx.new(|_| super::links::Links::new(state.clone(), bot.clone()));
        Self {
            links,
            bot,
            state,
            owned: None,
            asked: false,
            busy: false,
            error: None,
        }
    }

    /// The bot was read again: its name and links may be others
    pub fn refresh(&mut self, bot: &Value, user: &Value, cx: &mut Context<Self>) {
        self.bot = bot_of(&self.bot.id, bot, user);
        self.asked = false;
        cx.notify();
    }

    /// `new`, `edit <step>`, `prove`, `try`, `delete`, `reload`
    #[cfg(debug_assertions)]
    fn dev(&mut self, arg: &str, cx: &mut Context<Self>) {
        let (what, rest) = arg.split_once(' ').unwrap_or((arg, ""));
        let step = rest
            .parse::<usize>()
            .ok()
            .and_then(|i| STEPS.get(i))
            .copied()
            .unwrap_or(Step::About);
        let what = what.to_owned();
        let me = cx.entity();
        let Some(main) = crate::redraw::main_handle(cx) else {
            return;
        };
        cx.defer(move |cx| {
            let _ = main.update(cx, |_, window, cx| {
                me.update(cx, |this, cx| match what.as_str() {
                    "edit" => this.edit(step, window, cx),
                    "prove" => {
                        if let Some(h) = this
                            .owned
                            .clone()
                            .flatten()
                            .and_then(|o| o.unproved_hosts.first().cloned())
                        {
                            this.prove(&h, window, cx)
                        }
                    }
                    "link" => this.links.update(cx, |l, cx| l.dev(window, cx)),
                    "try" => this.try_it(false, window, cx),
                    "try-test" => this.try_it(true, window, cx),
                    "delete" => this.ask_delete(window, cx),
                    _ => {
                        this.asked = false;
                        cx.notify();
                    }
                })
            });
        });
    }

    fn load(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.asked = true;
        self.error = None;
        #[cfg(debug_assertions)]
        if let Some(o) = super::dev::owned() {
            self.owned = Some(o);
            return;
        }
        let bot = self.bot.id.clone();
        call(
            &self.state.clone(),
            window,
            cx,
            move |api| async move { api.bot_room_app(&bot).await },
            |this: &mut Self, r, _, cx| {
                match r {
                    Ok(o) => this.owned = Some(o),
                    Err((e, _)) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }

    fn on_owned(&self, cx: &mut Context<Self>) -> OnOwned {
        let me = cx.entity().downgrade();
        Rc::new(move |o, cx: &mut App| {
            let _ = me.update(cx, |this, cx| {
                this.owned = Some(Some(o));
                this.error = None;
                cx.notify();
            });
        })
    }

    fn edit(&mut self, step: Step, window: &mut Window, cx: &mut Context<Self>) {
        let me = cx.entity().downgrade();
        let owned = self.on_owned(cx);
        let saved: editor::OnSaved = Rc::new(move |o, bot, cx: &mut App| {
            let _ = me.update(cx, |this, _| this.bot = bot);
            owned(o, cx);
        });
        editor::open(
            &self.state.clone(),
            self.bot.clone(),
            self.owned.clone().flatten(),
            step,
            saved,
            window,
            cx,
        );
    }

    fn prove(&mut self, host: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(o) = self.owned.clone().flatten() else {
            return;
        };
        let done = self.on_owned(cx);
        proof::open(
            &self.state.clone(),
            &self.bot.id,
            host,
            &o.proof,
            done,
            window,
            cx,
        );
    }

    /// Sends one change; the answer is the activity as it is now
    fn change<Fut>(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
        go: impl FnOnce(zrzur_core::Api, String) -> Fut,
    ) where
        Fut: std::future::Future<Output = Result<RoomAppOwned, zrzur_core::ApiError>>
            + Send
            + 'static,
    {
        if std::mem::replace(&mut self.busy, true) {
            return;
        }
        self.error = None;
        cx.notify();
        let bot = self.bot.id.clone();
        call(
            &self.state.clone(),
            window,
            cx,
            move |api| go(api, bot),
            |this: &mut Self, r, _, cx| {
                this.busy = false;
                match r {
                    Ok(o) => this.owned = Some(Some(o)),
                    Err((e, _)) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }

    fn let_testers_in(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(o) = self.owned.clone().flatten() else {
            return;
        };
        let mut data = Draft::of(Some(&o.app), "").sent();
        data.state = Some(RoomAppState::Testing);
        self.change(window, cx, |api, bot| async move {
            api.save_bot_room_app(&bot, &data).await
        });
    }

    /// Opens the start card in the voice room the owner is in; `test`: of the
    /// test version beside the published one
    fn try_it(&mut self, test: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(o) = self.owned.clone().flatten() else {
            return;
        };
        let room = crate::voice::current_channel(cx).filter(|r| {
            let s = self.state.read(cx);
            matches!(s.store.channels.get(r), Some(Channel::TextChannel { server, .. }) if room_app::of_server(server).enabled)
        });
        #[cfg(debug_assertions)]
        let room = room.or_else(|| super::dev::on().then(String::new));
        let Some(room) = room else {
            self.error = Some(
                t("Join a voice room first, on a server that has activities switched on.")
                    .into_owned(),
            );
            return cx.notify();
        };
        self.error = None;
        let a = o.app;
        let card = RoomAppCard {
            icon: None,
            colour: a.colour,
            preview: a.preview,
            kind: a.kind,
            tags: a.tags,
            min_people: a.min_people,
            purchases: a.purchases,
            places: a.places,
            support_url: None,
            app_id: self.bot.id.clone(),
            name: self.bot.name.clone(),
            developer: a.developer,
            description: a.description,
            cover: a.cover,
            max_people: a.max_people,
            platforms: a.platforms,
            orientation: a.orientation,
            age: a.age,
            permissions: a.permissions,
            terms_of_service_url: self.bot.terms.clone(),
            privacy_policy_url: self.bot.privacy.clone(),
            test: test || a.state != RoomAppState::Published,
            can_test: a.state == RoomAppState::Published && a.test_target.is_some(),
            installed: true,
        };
        let join = joined::testing(&room, &card.app_id)
            .filter(|_| test)
            .map(|r| r.0);
        start::open_card(
            &self.state.clone(),
            &room,
            card,
            None,
            &[],
            join,
            window,
            cx,
        );
    }

    fn ask_delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let me = cx.entity().downgrade();
        let ask = gpui::AppContext::new(cx, |_| AskDelete {
            tab: me,
            state: self.state.clone(),
            bot: self.bot.clone(),
            busy: false,
            error: None,
        });
        frame::open(window, cx, frame::CARD, false, ask);
    }

    // ---------------------------------------------------------- what is drawn

    fn nothing_yet(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        v_flex()
            .w_full()
            .py(px(40.))
            .gap(px(12.))
            .items_center()
            .child(crate::ui::kit::icon(SIGN, 40., p.fg_muted))
            .child(
                v_flex()
                    .items_center()
                    .gap(px(4.))
                    .child(div().text_size(px(18.)).line_height(px(24.)).font_weight(FontWeight::SEMIBOLD).text_color(p.fg_primary).child(crate::ui::dir_text::says_line(if super::in_chats(self.state.read(cx)) { t("Your bot can open a page in voice rooms and chats") } else { t("Your bot can open a page inside voice rooms") })))
                    .child(div().text_size(px(14.)).line_height(px(20.)).text_color(p.fg_secondary).child(crate::ui::dir_text::says_line(t("A game or a tool that people use together. You need a web page of your own.")))),
            )
            .child(parts::button(p, "room-app-new", t("Set up an activity").into_owned(), Variant::Filled).on_click(cx.listener(|this, _, window, cx| this.edit(Step::About, window, cx))))
            .child(self.guide(p))
            .into_any_element()
    }

    /// To the guide for developers, in the browser
    fn guide(&self, p: &Palette) -> AnyElement {
        const GUIDE: &str = "https://github.com/zrzur/sdk-js/blob/main/docs/guide/activities.md#first-game-in-five-minutes";
        let hover = p.fg_primary;
        hrow()
            .id("room-app-guide")
            .role(gpui::Role::Link)
            .gap(px(6.))
            .text_size(px(14.))
            .text_color(p.link)
            .cursor_pointer()
            .hover(move |d| d.text_color(hover))
            .on_click(|_, window, cx| {
                crate::ui::link_open::open_user_link(GUIDE, GUIDE, window, cx)
            })
            .child(crate::ui::kit::icon("books", 16., p.link))
            .child(crate::ui::dir_text::says_line(t(
                "Guide: first game in five minutes",
            )))
            .into_any_element()
    }

    fn head(&self, p: &Palette, o: &RoomAppOwned, cx: &mut Context<Self>) -> AnyElement {
        let a = &o.app;
        let what = match a.state {
            _ if a.stopped => {
                t("The Zrzur team paused it. You can change it; only they can start it again.")
            }
            RoomAppState::Draft if !o.unproved_hosts.is_empty() => {
                t("Prove that the addresses are yours, then your testers can open it.")
            }
            RoomAppState::Draft => t("Nobody can open it yet."),
            RoomAppState::Testing => t("You and your testers can open it."),
            RoomAppState::Review => {
                t("The Zrzur team looks at it. You and your testers can still open it.")
            }
            RoomAppState::Published if has_test(o) => t(
                "Everyone can open it where a server allows it. Your test version stands beside it, only for you and your testers.",
            ),
            RoomAppState::Published => t("Everyone can open it where a server allows it."),
            RoomAppState::Paused => t("Nobody can open it until you go on."),
        };
        let mut buttons = hrow().flex_none().gap(px(8.));
        let ready = o.unproved_hosts.is_empty();
        match a.state {
            RoomAppState::Draft if ready => {
                buttons = buttons.child(
                    parts::button(
                        p,
                        "room-app-testing",
                        t("Let testers in").into_owned(),
                        Variant::Filled,
                    )
                    .on_click(cx.listener(|this, _, window, cx| this.let_testers_in(window, cx))),
                );
            }
            RoomAppState::Draft => {}
            RoomAppState::Paused => {
                if !a.stopped {
                    buttons = buttons.child(
                        parts::button(
                            p,
                            "room-app-go-on",
                            t("Go on").into_owned(),
                            Variant::Filled,
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.change(window, cx, |api, bot| async move {
                                api.pause_bot_room_app(&bot, false).await
                            })
                        })),
                    );
                }
            }
            _ => {
                buttons = buttons
                    .child(
                        parts::button(p, "room-app-pause", t("Pause").into_owned(), Variant::Tonal)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.change(window, cx, |api, bot| async move {
                                    api.pause_bot_room_app(&bot, true).await
                                })
                            })),
                    )
                    .when(has_test(o), |d| {
                        d.child(
                            parts::button(
                                p,
                                "room-app-try-test",
                                t("Open test version").into_owned(),
                                Variant::Tonal,
                            )
                            .on_click(
                                cx.listener(|this, _, window, cx| this.try_it(true, window, cx)),
                            ),
                        )
                    })
                    .child(
                        parts::button(
                            p,
                            "room-app-try",
                            t("Open in my room").into_owned(),
                            Variant::Filled,
                        )
                        .on_click(
                            cx.listener(|this, _, window, cx| this.try_it(false, window, cx)),
                        ),
                    );
            }
        }
        let narrow = crate::ui::screens::phone();
        parts::panel(p)
            .p(px(16.))
            .child(
                hrow()
                    .w_full()
                    .gap(px(16.))
                    .items_center()
                    .when(narrow, |d| d.flex_wrap())
                    .child(cover(
                        self.state.read(cx),
                        a.cover.as_ref(),
                        &self.bot.id,
                        144.,
                        81.,
                    ))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(4.))
                            .child(
                                hrow()
                                    .w_full()
                                    .gap(px(12.))
                                    .items_center()
                                    .child(
                                        div()
                                            .min_w_0()
                                            .truncate()
                                            .text_size(px(18.))
                                            .line_height(px(24.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(p.fg_primary)
                                            .child(name_one(self.bot.name.clone())),
                                    )
                                    .child(dot(p, state_color(p, a.state), state_word(a.state))),
                            )
                            .child(
                                div()
                                    .w_full()
                                    .text_size(px(14.))
                                    .line_height(px(20.))
                                    .text_color(p.fg_secondary)
                                    .child(says(what)),
                            ),
                    )
                    .child(buttons.when(self.busy, |d| d.opacity(0.5))),
            )
            .into_any_element()
    }

    /// The parts of it, as the card has its steps
    fn parts(&self, p: &Palette, o: &RoomAppOwned, cx: &mut Context<Self>) -> AnyElement {
        let a = &o.app;
        // the servers behind it, the page's first
        let mut hosts: Vec<&str> = vec![];
        for m in a
            .mappings
            .iter()
            .filter(|m| m.prefix == "/")
            .chain(a.mappings.iter().filter(|m| m.prefix != "/"))
        {
            let host = m
                .target
                .split("://")
                .last()
                .unwrap_or_default()
                .split('/')
                .next()
                .unwrap_or_default();
            if !hosts.contains(&host) {
                hosts.push(host);
            }
        }
        let mut sec = section(t("Your activity").into_owned());
        for step in STEPS {
            let (icon, line) = match step {
                Step::About => (
                    L::Info,
                    if a.description.is_empty() {
                        made_by(&a.developer)
                    } else {
                        a.description.clone()
                    },
                ),
                Step::Sort => (
                    L::LayoutGrid,
                    match a.kind.as_deref().and_then(words::kind) {
                        Some(k) => std::iter::once(k)
                            .chain(words::tags(&a.tags).into_iter().filter(|w| {
                                words::kind(a.kind.as_deref().unwrap_or_default()).as_ref()
                                    != Some(w)
                            }))
                            .collect::<Vec<_>>()
                            .join(" · "),
                        None => t("Not chosen yet").into_owned(),
                    },
                ),
                Step::Address => (L::Link, hosts.join(" · ")),
                Step::Places => (
                    L::Monitor,
                    format!("{} · {}", people(a.max_people), age_word(a.age)),
                ),
                Step::Asks => (
                    L::ShieldCheck,
                    if a.permissions.is_empty() {
                        t("Nothing").into_owned()
                    } else {
                        a.permissions
                            .iter()
                            .map(|x| permission_name(x.id))
                            .collect::<Vec<_>>()
                            .join(" · ")
                    },
                ),
                Step::Looks => (
                    L::Image,
                    if a.cover.is_some() {
                        t("Your own picture").into_owned()
                    } else {
                        t("The drawn picture of your bot").into_owned()
                    },
                ),
                Step::Try if a.testers.is_empty() => (L::Users, t("Only you").into_owned()),
                Step::Try => (
                    L::Users,
                    t_args(
                        "{0} of {1}",
                        &[
                            ("0", (a.testers.len() as i64).into()),
                            ("1", (super::rules::MAX_TESTERS as i64).into()),
                        ],
                    ),
                ),
            };
            let me = cx.entity().downgrade();
            sec = sec.row(
                row(
                    SharedString::from(format!("room-app-part-{step:?}")),
                    step_word(step),
                )
                .icon(icon)
                .description(line)
                .navigational()
                .on_click(move |window, cx| {
                    let _ = me.update(cx, |this, cx| this.edit(step, window, cx));
                }),
            );
        }
        sec.render(p)
    }

    /// What the Zrzur team wrote when it sent it back or stopped it
    fn sent_back(
        &self,
        p: &Palette,
        o: &RoomAppOwned,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let note = o.app.note.clone().filter(|n| !n.trim().is_empty());
        if note.is_none() && o.app.returned_for.is_empty() {
            return None;
        }
        // the old name is back: nothing is left to put right
        if o.app.state == RoomAppState::Published && !o.look_changed && o.app.new_look.is_none() {
            return None;
        }
        let mut sec = section(t("From the Zrzur team").into_owned());
        for (i, point) in o.app.returned_for.iter().enumerate() {
            let (word, step) = match point.as_str() {
                "sign_in" => (
                    t("How people sign in: only with Zrzur, never with a password"),
                    None,
                ),
                "description" => (t("What it says about itself"), Some(Step::About)),
                "age" => (t("For whom it is"), Some(Step::Places)),
                "links" => (t("Its pages: terms, privacy, support"), Some(Step::About)),
                "permissions" => (t("What it asks for"), Some(Step::Asks)),
                _ => continue,
            };
            let mut r = row(("room-app-point", i), word.into_owned()).icon(L::Info);
            if let Some(step) = step {
                let me = cx.entity().downgrade();
                r = r.navigational().on_click(move |window, cx| {
                    let _ = me.update(cx, |this, cx| this.edit(step, window, cx));
                });
            }
            sec = sec.row(r);
        }
        if let Some(note) = note {
            sec = sec.child(
                div().w_full().p(px(16.)).child(
                    div()
                        .w_full()
                        .text_size(px(14.))
                        .line_height(px(20.))
                        .text_color(p.fg_primary)
                        .child(says(note)),
                ),
            );
        }
        Some(sec.render(p))
    }

    /// People see the name and the picture the team saw
    fn new_look(
        &self,
        p: &Palette,
        o: &RoomAppOwned,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        // paused, only a name that waits is worth a word
        let paused = o.app.state == RoomAppState::Paused && o.app.new_look.is_some();
        if !paused
            && (o.app.state != RoomAppState::Published
                || !(o.look_changed || o.app.new_look.is_some()))
        {
            return None;
        }
        let line = if paused {
            t("The Zrzur team looks at them once you go on.")
        } else if o.look_changed {
            t("People see the ones the Zrzur team has looked at. Send the new ones in.")
        } else {
            t("The Zrzur team looks at them. Until then people see the old ones.")
        };
        let mut r = row("room-app-look", t("New name or picture").into_owned())
            .icon(L::Image)
            .description(line.into_owned());
        if o.look_changed && !paused {
            r = r.control(
                parts::row_button(
                    p,
                    "room-app-look-send",
                    t("Send to review").into_owned(),
                    Variant::Filled,
                )
                .on_click(cx.listener(|this, _, window, cx| {
                    this.change(window, cx, |api, bot| async move {
                        api.submit_bot_room_app(&bot).await
                    })
                })),
            );
        }
        Some(section(t("Name and picture").into_owned()).row(r).render(p))
    }

    fn proofs(&self, p: &Palette, o: &RoomAppOwned, cx: &mut Context<Self>) -> Option<AnyElement> {
        // published ones have a week to put a lost proof back
        let lost: Vec<&str> = o
            .app
            .verified_hosts
            .iter()
            .filter(|h| h.lost_at.is_some() && !o.unproved_hosts.contains(&h.host))
            .map(|h| h.host.as_str())
            .collect();
        if o.unproved_hosts.is_empty() && lost.is_empty() {
            return None;
        }
        let mut sec = section(t("Addresses to prove").into_owned());
        for (i, (host, gone)) in o
            .unproved_hosts
            .iter()
            .map(|h| (h.clone(), false))
            .chain(lost.iter().map(|h| (h.to_string(), true)))
            .enumerate()
        {
            let h = host.clone();
            let mut r = row(("room-app-host", i), host).icon(L::Globe);
            if gone {
                r = r.description(
                    t("The proof is gone. Put it back within a week, or the activity pauses.")
                        .into_owned(),
                );
            }
            sec = sec.row(
                r.control(
                    parts::row_button(
                        p,
                        ("room-app-prove", i),
                        t("Prove").into_owned(),
                        Variant::Tonal,
                    )
                    .on_click(cx.listener(move |this, _, window, cx| this.prove(&h, window, cx))),
                ),
            );
        }
        Some(sec.render(p))
    }

    /// Before everybody can open it: what is there, what is missing
    fn review(&self, p: &Palette, o: &RoomAppOwned, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !matches!(o.app.state, RoomAppState::Draft | RoomAppState::Testing) || o.app.stopped {
            return None;
        }
        let list = needs(
            &o.app,
            &o.unproved_hosts,
            &self.bot.terms,
            &self.bot.privacy,
            &self.bot.support,
        );
        let ready = o.app.state == RoomAppState::Testing && list.iter().all(|n| n.1);
        let mut lines = v_flex().w_full().gap(px(8.));
        for (need, there) in list {
            let word = match need {
                Need::Proof => t("The addresses are proved to be yours"),
                Need::Terms => t("A page with your terms"),
                Need::Privacy => t("A page about privacy"),
                Need::Support => t("A page where people reach you"),
                Need::Kind => t("What kind it is"),
                Need::Cover => t("A cover"),
                Need::Description => t("One line about it"),
            };
            let line = dot(
                p,
                if there {
                    crate::ui::home_kit::tok::success()
                } else {
                    p.warning
                },
                word.into_owned(),
            );
            // what is missing leads to where it is put in
            let step = match need {
                Need::Proof | Need::Terms | Need::Privacy | Need::Support | Need::Description
                    if there =>
                {
                    None
                }
                Need::Proof => None,
                Need::Terms | Need::Privacy | Need::Support | Need::Description => {
                    Some(Step::About)
                }
                Need::Kind => Some(Step::Sort).filter(|_| !there),
                Need::Cover => Some(Step::Looks).filter(|_| !there),
            };
            lines = lines.child(match step {
                None => line,
                Some(step) => hrow()
                    .id(SharedString::from(format!("room-app-need-{need:?}")))
                    .role(gpui::Role::Button)
                    .gap(px(8.))
                    .cursor_pointer()
                    .child(line)
                    .child(
                        div()
                            .text_size(px(13.))
                            .line_height(px(18.))
                            .text_color(p.link)
                            .child(says(t("Add"))),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| this.edit(step, window, cx)))
                    .into_any_element(),
            });
        }
        if o.app.state == RoomAppState::Draft {
            lines = lines.child(
                hrow()
                    .id("room-app-need-testing")
                    .role(gpui::Role::Button)
                    .gap(px(8.))
                    .child(dot(
                        p,
                        p.warning,
                        t("Your testers were let in").into_owned(),
                    ))
                    .when(o.unproved_hosts.is_empty(), |d| {
                        d.cursor_pointer()
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .line_height(px(18.))
                                    .text_color(p.link)
                                    .child(says(t("Let testers in"))),
                            )
                            .on_click(
                                cx.listener(|this, _, window, cx| this.let_testers_in(window, cx)),
                            )
                    }),
            );
        }
        Some(
            section(t("Publish").into_owned())
                .description(
                    t("A person of the Zrzur team looks at it before everyone can open it.")
                        .into_owned(),
                )
                .child(
                    parts::panel(p).p(px(16.)).child(
                        hrow()
                            .w_full()
                            .gap(px(16.))
                            .items_end()
                            .child(lines.flex_1().min_w_0())
                            .child(
                                parts::button(
                                    p,
                                    "room-app-submit",
                                    t("Send to review").into_owned(),
                                    Variant::Filled,
                                )
                                .flex_none()
                                .when(!ready || self.busy, |d| d.opacity(0.5))
                                .on_click(cx.listener(
                                    move |this, _, window, cx| {
                                        if ready {
                                            this.change(window, cx, |api, bot| async move {
                                                api.submit_bot_room_app(&bot).await
                                            });
                                        }
                                    },
                                )),
                            ),
                    ),
                )
                .render(p),
        )
    }
}

impl Render for ActivityTab {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.asked {
            self.load(window, cx);
        }
        let p = colors(cx);
        let mut error = self.error.clone().map(|e| {
            div()
                .w_full()
                .text_size(px(14.))
                .line_height(px(20.))
                .text_color(p.error)
                .child(says(e))
        });
        let body = match self.owned.clone() {
            None if self.error.is_some() => hrow()
                .child(
                    parts::button(
                        &p,
                        "room-app-again",
                        t("Try again").into_owned(),
                        Variant::Tonal,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.asked = false;
                        cx.notify();
                    })),
                )
                .into_any_element(),
            None => div()
                .w_full()
                .py(px(24.))
                .flex()
                .justify_center()
                .child(frame::spinner(p.fg_secondary, "room-app-wait"))
                .into_any_element(),
            Some(None) => self.nothing_yet(&p, cx),
            Some(Some(o)) => {
                let danger = (!o.app.stopped).then(|| {
                    section(t("Danger zone").into_owned())
                        .row(
                            row("room-app-delete", t("Delete activity").into_owned())
                                .icon(L::Trash)
                                .danger(true)
                                .description(crate::ui::home_kit::says(t(
                                    "The bot stays. Rooms where it is open close it at once.",
                                )))
                                .control(
                                    parts::row_button(
                                        &p,
                                        "room-app-delete-btn",
                                        t("Delete").into_owned(),
                                        Variant::Danger,
                                    )
                                    .on_click(cx.listener(
                                        |this, _, window, cx| this.ask_delete(window, cx),
                                    )),
                                ),
                        )
                        .render(&p)
                });
                v_flex()
                    .w_full()
                    .gap(px(24.))
                    // under the buttons: they stay where they are
                    .child(
                        v_flex()
                            .w_full()
                            .gap(px(8.))
                            .child(self.head(&p, &o, cx))
                            .children(error.take()),
                    )
                    .children(self.sent_back(&p, &o, cx))
                    .children(self.new_look(&p, &o, cx))
                    .children(self.proofs(&p, &o, cx))
                    .child(self.parts(&p, &o, cx))
                    .children(self.review(&p, &o, cx))
                    // only an activity everybody can open is worth a link
                    .when(
                        o.app.state == RoomAppState::Published && !o.app.stopped,
                        |d| d.child(self.links.clone()),
                    )
                    .child(self.guide(&p))
                    .children(danger)
                    .into_any_element()
            }
        };
        v_flex().w_full().gap(px(16.)).children(error).child(body)
    }
}

/// "Delete the activity?"
struct AskDelete {
    tab: gpui::WeakEntity<ActivityTab>,
    state: Entity<AppState>,
    bot: Bot,
    busy: bool,
    error: Option<String>,
}

impl Render for AskDelete {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let me = cx.entity().downgrade();
        Frame::new("room-app-delete-ask")
            .title(t_args("Delete the activity of {0}?", &[("0", self.bot.name.clone().into())]))
            .description(t("Its addresses, testers and what people allowed it are gone. This can't be undone.").into_owned())
            .danger()
            .show_close(false)
            .actions_at_end()
            .error(self.error.clone())
            .action(Action::cancel())
            .action(Action::new(t("Delete").into_owned()).loading(self.busy).on_click(move |window, cx| {
                let _ = me.update(cx, |this, cx| {
                    if std::mem::replace(&mut this.busy, true) {
                        return;
                    }
                    cx.notify();
                    let bot = this.bot.id.clone();
                    call(
                        &this.state.clone(),
                        window,
                        cx,
                        move |api| async move { api.delete_bot_room_app(&bot).await },
                        |this: &mut Self, r, window, cx| {
                            this.busy = false;
                            match r {
                                Ok(()) => {
                                    let _ = this.tab.update(cx, |t, cx| {
                                        t.owned = Some(None);
                                        cx.notify();
                                    });
                                    frame::close(window, cx);
                                }
                                Err((e, _)) => this.error = Some(e),
                            }
                            cx.notify();
                        },
                    );
                });
            }))
    }
}

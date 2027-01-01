//! The start card: who made it, what it sees, what it asks for. It comes
//! before anything opens, however the person got here; the page opens on
//! their press on Play.

use gpui::{App, prelude::FluentBuilder as _};
use gpui::{
    AppContext as _, Context, Entity, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, StatefulInteractiveElement as _, Styled as _, Window, div, px,
};
use gpui_component::v_flex;
use zrzur_core::models::Channel;
use zrzur_core::room_app::{
    DataStartRoomApp, RoomAppCard, RoomAppPermission, RoomAppPlatform, RoomAppStarted,
};
use zrzur_i18n::t;

use super::{call_or, cover, link, made_by, permission_name, rules, test_mark};
use crate::state::AppState;
use crate::ui::activity::{Came, came, joined, keep_came};
use crate::ui::colors;
use crate::ui::dir_text::{has_rtl, name_one, says, says_line};
use crate::ui::kit::hrow;
use crate::ui::modals::event_parts;
use crate::ui::modals::frame::{self, Action, Frame};
use crate::ui::settings::parts;

pub struct StartCard {
    state: Entity<AppState>,
    room: String,
    app: RoomAppCard,
    /// what is asked on the card; each off at first
    asks: Vec<(RoomAppPermission, bool)>,
    /// the answers are sent (else: use those given before, or ask)
    asking: bool,
    /// the session that runs already
    join: Option<String>,
    /// what the shared link said that led here
    came: Came,
    busy: bool,
    error: Option<String>,
    hold: frame::Hold,
}

/// Shows the card. `answered`: what the person was asked for and answered
/// before (`None`: never opened it). `allowed` keeps what they allowed.
pub fn open_card(
    state: &Entity<AppState>,
    room: &str,
    app: RoomAppCard,
    answered: Option<&[RoomAppPermission]>,
    allowed: &[RoomAppPermission],
    join: Option<String>,
    window: &mut Window,
    cx: &mut App,
) {
    let wanted: Vec<_> = app.permissions.iter().map(|a| a.id).collect();
    let asking = rules::asks_new(&wanted, answered);
    let asks = wanted
        .into_iter()
        .map(|p| (p, allowed.contains(&p)))
        .collect();
    let came = came(room, &app.app_id);
    let view = cx.new(|_| StartCard {
        state: state.clone(),
        room: room.to_owned(),
        app,
        asks,
        asking,
        join,
        came,
        busy: false,
        error: None,
        hold: frame::Hold::default(),
    });
    frame::open(window, cx, frame::CARD, false, view.clone());
    crate::ui::modals::dev_view(cx, &view, StartCard::dev);
}

/// The person pressed Play (or Join): opens it, or shows the card when the
/// server says there is something to ask. The caller's box closes first.
pub(super) fn play<V: 'static>(
    state: &Entity<AppState>,
    room: &str,
    app: &RoomAppCard,
    data: DataStartRoomApp,
    window: &Window,
    cx: &mut Context<V>,
    failed: impl FnOnce(&mut V, String, &mut Context<V>) + 'static,
) {
    play_from(state, room, app, data, None, window, cx, failed)
}

/// How a place that is no box closes itself
pub(super) type Closes = Box<dyn FnOnce(&mut App)>;

/// [`play`] from a place that may be no box
pub(super) fn play_from<V: 'static>(
    state: &Entity<AppState>,
    room: &str,
    app: &RoomAppCard,
    mut data: DataStartRoomApp,
    closes: Option<Closes>,
    window: &Window,
    cx: &mut Context<V>,
    failed: impl FnOnce(&mut V, String, &mut Context<V>) + 'static,
) {
    data.test = app.beside();
    let (st, room2, app2, join) = (
        state.clone(),
        room.to_owned(),
        app.clone(),
        data.join.clone(),
    );
    let (room, id) = (room.to_owned(), app.app_id.clone());
    let (state2, room3) = (state.clone(), room.clone());
    let from = Came {
        custom: data.custom_id.clone(),
        referrer: data.referrer_id.clone(),
    };
    let custom = from.custom.clone();
    let away = move |window: &mut Window, cx: &mut App| match closes {
        Some(close) => close(cx),
        None => frame::close(window, cx),
    };
    call_or(
        state,
        window,
        cx,
        move |api| async move { api.start_room_app(&room, &id, &data).await },
        move |v, r, window, cx| match r {
            Ok(RoomAppStarted::Opened(opened)) => {
                away(window, cx);
                // hung up, or in another room meanwhile
                if crate::ui::activity::stands_in(&st, &room2, cx) {
                    // it stands in the room or chat, wherever it was started
                    crate::ui::activity::shown::go_to(&st, &room2, cx);
                    link::open_room_app(&st, &room2, &app2, opened, custom, window, cx);
                }
            }
            Ok(RoomAppStarted::ConsentNeeded { mut app, allowed }) => {
                away(window, cx);
                app.can_test = app2.can_test;
                keep_came(&room2, &app2.app_id, from);
                cx.defer_in(window, move |_, window, cx| {
                    open_card(&st, &room2, *app, None, &allowed, join, window, cx)
                });
            }
            Err((e, _)) => failed(v, e, cx),
        },
        // closed before the answer: nobody stays in without a page
        move |r, cx| {
            if matches!(r, RoomAppStarted::Opened(_))
                && joined::here(&state2, cx).is_none_or(|h| h.room != room3)
                && let Some(api) = state2.read(cx).api.clone()
            {
                cx.spawn(async move |_| {
                    drop(
                        crate::runtime::run(async move { api.leave_room_activity(&room3).await })
                            .await,
                    )
                })
                .detach();
            }
        },
    );
}

impl StartCard {
    /// `allow <n>`, `play`
    fn dev(&mut self, cmd: &str, arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            "allow" => {
                if let Some(a) = arg.parse::<usize>().ok().and_then(|i| self.asks.get_mut(i)) {
                    a.1 = !a.1;
                }
            }
            "play" => self.play(window, cx),
            _ => {}
        }
        cx.notify();
    }

    fn play(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.busy, true) {
            return;
        }
        self.error = None;
        cx.notify();
        let consents = self.asking.then(|| {
            self.asks
                .iter()
                .filter(|(_, on)| *on)
                .map(|(p, _)| *p)
                .collect()
        });
        let data = DataStartRoomApp {
            consents,
            join: self.join.clone(),
            platform: Some(RoomAppPlatform::Desktop),
            lang: Some(zrzur_i18n::locale().code().to_owned()),
            custom_id: self.came.custom.clone(),
            referrer_id: self.came.referrer.clone(),
            ..Default::default()
        };
        play(
            &self.state.clone(),
            &self.room,
            &self.app,
            data,
            window,
            cx,
            |this, e, cx| {
                this.busy = false;
                this.error = Some(e);
                cx.notify();
            },
        );
    }
}

impl Render for StartCard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let me = cx.entity().downgrade();
        let s = self.state.read(cx);
        let a = &self.app;
        let my = s.store.me.clone().unwrap_or_default();
        let private = matches!(
            s.store.channels.get(&self.room),
            Some(Channel::DirectMessage { .. } | Channel::Group { .. })
        );
        let encrypted = crate::e2ee::is_encrypted(&self.room, cx);
        let label = |text: String| {
            div()
                .w_full()
                .text_size(px(16.))
                .line_height(px(20.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(p.fg_primary)
                .child(says(text))
        };
        // what it sees, as it sees it
        let sees = hrow()
            .w_full()
            .gap(px(8.))
            .items_center()
            .text_size(px(14.))
            .line_height(px(20.))
            .text_color(p.fg_primary)
            .child(crate::ui::avatar::avatar(
                crate::ui::avatar::user_avatar(s, &my, None),
                24.,
                &p,
                None,
            ))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(name_one(crate::ui::people::name(s, &my, None))),
            );
        let mut body = v_flex()
            .w_full()
            .gap(px(20.))
            // in a low window the facts come first, the picture not at all
            .when(a.test, |d| d.child(div().w_full().text_size(px(14.)).line_height(px(20.)).text_color(p.fg_primary).child(says(t("This version has not been reviewed yet.")))))
            .when(window.viewport_size().height >= px(640.), |d| d.child(cover(s, a.cover.as_ref(), &a.app_id, event_parts::INNER, if window.viewport_size().height >= px(860.) { event_parts::INNER * 9. / 16. } else { 168. }).w_full()))
            .child(v_flex().w_full().gap(px(8.)).child(label(t("It sees your name and picture").into_owned())).child(sees).child(
                // not a choice: every page gets both ids in its address
                div()
                    .w_full()
                    .text_size(px(13.))
                    .line_height(px(18.))
                    .text_color(p.fg_secondary)
                    .child(says(if private { t("It does not learn which chat it runs in, only a number made for it.") } else { t("It always learns which room and server it runs in, as numbers, not names.") })),
            ));
        if self.asking && !self.asks.is_empty() {
            let mut list = parts::untitled();
            for (i, (what, on)) in self.asks.iter().enumerate() {
                let reason = a
                    .permissions
                    .iter()
                    .find(|x| x.id == *what)
                    .map(|x| x.reason.clone())
                    .unwrap_or_default();
                let me = me.clone();
                list = list.row(
                    parts::row(("room-app-ask", i), permission_name(*what))
                        // the developer's words, in quotation marks
                        .description(crate::ui::dir_text::says_line(format!("“{reason}”")))
                        .control(parts::toggle(
                            &p,
                            ("room-app-ask-toggle", i),
                            *on,
                            move |v, _, cx| {
                                let _ = me.update(cx, |this, cx| {
                                    this.asks[i].1 = v;
                                    cx.notify();
                                });
                            },
                        )),
                );
            }
            body = body.child(
                v_flex()
                    .w_full()
                    .gap(px(8.))
                    .child(label(t("It also asks for").into_owned()))
                    .child(list.render(&p)),
            );
        }
        let page = |id: &'static str, word: String, url: &str| {
            let url = url.to_owned();
            let hover = p.fg_primary;
            div()
                .id(id)
                .flex_none()
                .cursor_pointer()
                .text_color(p.link)
                .hover(move |d| d.text_color(hover))
                .on_click(move |_, window, cx| {
                    crate::ui::link_open::open_user_link(&url, &url, window, cx)
                })
                .child(says_line(word))
        };
        body = body.child(
            v_flex()
                .w_full()
                .gap(px(4.))
                .text_size(px(13.))
                .line_height(px(18.))
                .text_color(p.fg_secondary)
                .child(says(t("It runs on the developer's server and is not part of Zrzur. What you do in it is not end-to-end encrypted.")))
                .when(encrypted, |d| d.child(div().text_color(p.fg_primary).child(says(t("The activity is not part of the encryption.")))))
                .child(says(t("Zrzur never asks for your password in an activity.")))
                .child(
                    hrow()
                        .w_full()
                        .gap(px(16.))
                        .when(!a.terms_of_service_url.is_empty(), |d| d.child(page("room-app-terms", t("Terms").into_owned(), &a.terms_of_service_url)))
                        .when(!a.privacy_policy_url.is_empty(), |d| d.child(page("room-app-privacy", t("Privacy").into_owned(), &a.privacy_policy_url))),
                ),
        );
        let by = hrow()
            .w_full()
            .gap(px(12.))
            .items_center()
            .child(div().min_w_0().child(says(made_by(&a.developer))))
            .when(a.test, |d| d.child(test_mark(&p)));
        let word = if self.join.is_some() {
            t("Join")
        } else {
            super::play()
        }
        .into_owned();
        Frame::new("room-app-start")
            .title(a.name.clone())
            // an Arabic name starts where the app's text starts
            .when(!crate::ui::is_rtl() && has_rtl(&a.name), |f| {
                f.title_el(name_one(&a.name))
            })
            .description_el(by)
            .show_close(false)
            .actions_at_end()
            .enter_plays(&self.hold)
            .more_below()
            .error(self.error.clone())
            .action(Action::cancel())
            .action(
                Action::new(word)
                    .loading(self.busy)
                    .on_click(move |window, cx| {
                        let _ = me.update(cx, |this, cx| this.play(window, cx));
                    }),
            )
            .child(body)
    }
}

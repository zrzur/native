//! "Sign in to …": the only way to sign in to an activity. The page asks its
//! library (`authorize`), the app shows this box over the page, and the page
//! gets a code for its own server. Nothing is typed, and nothing the page
//! wrote stands in it but the names the server has of it.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    App, AppContext as _, Context, Entity, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, StatefulInteractiveElement as _, Styled as _, Window, div, px,
};
use gpui_component::v_flex;
use zrzur_core::room_app::{DataRoomAppAuthorize, RoomAppAuthorized, RoomAppCard};
use zrzur_i18n::{t, t_args};

use super::plan::Entry;
use super::{apart, error_text, made_by, shelf, test_mark};
use crate::state::AppState;
use crate::ui::activity::joined::{self, Here};
use crate::ui::activity::{Reply, SignIn, close_when_over};
use crate::ui::colors;
use crate::ui::dir_text::{says, says_line};
use crate::ui::kit::hrow;
use crate::ui::modals::frame::{self, Action, Frame, Hold};

struct Ask {
    state: Entity<AppState>,
    /// the box is good for this only
    here: Here,
    app: RoomAppCard,
    wants: SignIn,
    reply: Reply<String>,
    hold: Hold,
    _over: Option<gpui::Subscription>,
    busy: bool,
    error: Option<String>,
}

/// What the activity gets with a scope; `None`: this app has no words for it,
/// so it is not asked for
pub(super) fn gets(scope: &str) -> Option<&'static str> {
    Some(match scope {
        "identify" => "Your name, username and picture, and the number of your account",
        "servers.read" => "The list of your servers, and which of them you own or manage",
        _ => return None,
    })
}

/// `reply` gets the code
pub fn ask(state: &Entity<AppState>, wants: SignIn, mut reply: Reply<String>, cx: &mut App) {
    let Some(here) =
        joined::here(state, cx).filter(|h| h.room == wants.room && h.session == wants.session)
    else {
        return;
    };
    if wants.scopes.is_empty() || wants.scopes.iter().any(|s| gets(s).is_none()) {
        return;
    }
    let Some(api) = state.read(cx).api.clone() else {
        return;
    };
    let state = state.clone();
    cx.spawn(async move |cx: &mut gpui::AsyncApp| {
        let place = wants.room.clone();
        let Ok(Ok(list)) = crate::runtime::run(async move { api.room_apps(&place).await }).await
        else {
            return;
        };
        let Some(app) = list.apps.into_iter().find(|a| a.app_id == wants.app) else {
            return;
        };
        let _ = cx.update(|cx| {
            // left meanwhile, or the person turned to something else
            if joined::here(&state, cx).as_ref() != Some(&here) || !wants.may_show() {
                return;
            }
            let Some(main) = crate::parity::popout::window_of_call(cx) else {
                return;
            };
            let _ = main.update(cx, |_, window, cx| {
                // in another box already: this one would lie over it
                if gpui_component::WindowExt::has_active_dialog(window, cx) {
                    return;
                }
                reply.shown();
                let view = cx.new(|cx| Ask {
                    state,
                    here,
                    app,
                    wants,
                    reply,
                    hold: Hold::default(),
                    _over: close_when_over(window, cx),
                    busy: false,
                    error: None,
                });
                frame::open(window, cx, frame::CARD, false, view.clone());
                crate::ui::modals::dev_view(cx, &view, Ask::dev);
            });
        });
    })
    .detach();
}

impl Ask {
    /// `save`: signs in
    fn dev(&mut self, cmd: &str, _: &str, window: &mut Window, cx: &mut Context<Self>) {
        if cmd == "save" {
            self.sign_in(window, cx);
        }
    }

    fn sign_in(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.hold.ready(window) {
            return;
        }
        if joined::here(&self.state, cx).as_ref() != Some(&self.here) {
            return frame::close(window, cx);
        }
        let Some(api) = self.state.read(cx).api.clone() else {
            return;
        };
        if std::mem::replace(&mut self.busy, true) {
            return;
        }
        self.error = None;
        cx.notify();
        let w = self.wants.clone();
        cx.spawn_in(window, async move |this, cx| {
            let data = DataRoomAppAuthorize {
                session: w.session,
                scopes: w.scopes,
                code_challenge: w.challenge,
                approve: true,
            };
            let r =
                crate::runtime::run(
                    async move { api.authorize_room_app(&w.room, &w.app, &data).await },
                )
                .await;
            // closed meanwhile: the page heard no, and the code ends unused
            let _ = this.update_in(cx, |this, window, cx| match r {
                Ok(Ok(RoomAppAuthorized::Code { code })) => {
                    if joined::here(&this.state, cx).as_ref() == Some(&this.here) {
                        this.reply.yes(code);
                    }
                    frame::close(window, cx);
                }
                failed => {
                    this.busy = false;
                    this.error = Some(match failed {
                        Ok(Err(e)) => error_text(&e),
                        _ => t("Something went wrong.").into_owned(),
                    });
                    cx.notify();
                }
            });
        })
        .detach();
    }
}

impl Render for Ask {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let me = cx.weak_entity();
        let s = self.state.read(cx);
        let my = s.store.me.clone().unwrap_or_default();
        let user = s.store.me().map(|u| u.username.clone()).unwrap_or_default();
        let small = || {
            div()
                .w_full()
                .text_size(px(13.))
                .line_height(px(18.))
                .text_color(p.fg_secondary)
        };
        let part = |title: String, lines: Vec<String>| {
            v_flex()
                .w_full()
                .gap(px(6.))
                .child(
                    div()
                        .w_full()
                        .text_size(px(15.))
                        .line_height(px(20.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.fg_primary)
                        .child(says(title)),
                )
                .children(lines.into_iter().map(|l| {
                    div()
                        .w_full()
                        .text_size(px(14.))
                        .line_height(px(20.))
                        .text_color(p.fg_secondary)
                        .child(says(l))
                }))
        };
        let page = |id: &'static str, word: String, url: String| {
            div()
                .id(id)
                .role(gpui::Role::Link)
                .flex_none()
                .cursor_pointer()
                .text_color(p.link)
                .hover(|d| d.underline())
                .on_click(move |_, window, cx| {
                    crate::ui::link_open::open_user_link(&url, &url, window, cx)
                })
                .child(says_line(word))
        };
        let app = &self.app;
        // the game and the person, side by side: what is joined here
        let both = hrow()
            .w_full()
            .justify_center()
            .gap(px(20.))
            .child(shelf::face(s, &Entry::App(Box::new(app.clone())), 72., &p))
            .child(crate::ui::kit::icon("arrows-left-right", 22., p.fg_muted))
            .child(crate::ui::avatar::avatar(
                crate::ui::avatar::user_avatar(s, &my, None),
                72.,
                &p,
                None,
            ));
        let name = crate::ui::people::name(s, &my, None);
        let head = v_flex()
            .w_full()
            .gap(px(4.))
            .items_center()
            .text_center()
            .child(
                div()
                    .w_full()
                    .text_size(px(20.))
                    .line_height(px(26.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(p.fg_primary)
                    .child(says(t_args(
                        "{0} wants to use your Zrzur account",
                        &[("0", apart(&app.name).into())],
                    ))),
            )
            .child(
                hrow()
                    .justify_center()
                    .gap(px(12.))
                    .child(small().w_auto().child(says_line(made_by(&app.developer))))
                    .when(app.test, |d| d.child(test_mark(&p))),
            )
            .child(small().child(says(t_args(
                "Signed in as {0}",
                &[(
                    "0",
                    format!("{} (\u{2066}@{user}\u{2069})", apart(&name)).into(),
                )],
            ))));
        let theirs = [
            ("sign-in-privacy", t("Privacy"), &app.privacy_policy_url),
            ("sign-in-terms", t("Terms"), &app.terms_of_service_url),
        ];
        let links = v_flex()
            .w_full()
            .gap(px(4.))
            .text_size(px(13.))
            .line_height(px(18.))
            .when(theirs.iter().any(|l| !l.2.is_empty()), |d| {
                let own = theirs
                    .into_iter()
                    .filter(|l| !l.2.is_empty())
                    .map(|(id, word, url)| page(id, word.into_owned(), url.clone()));
                d.child(
                    hrow()
                        .w_full()
                        .flex_wrap()
                        .gap(px(12.))
                        .child(
                            div()
                                .text_color(p.fg_secondary)
                                .child(says_line(t("From the developer:"))),
                        )
                        .children(own),
                )
            })
            .child(
                hrow()
                    .w_full()
                    .flex_wrap()
                    .gap(px(12.))
                    .child(
                        div()
                            .text_color(p.fg_secondary)
                            .child(says_line(t("From Zrzur:"))),
                    )
                    .child(page(
                        "sign-in-our-privacy",
                        t("Privacy").into_owned(),
                        crate::ui::login::auth::flows::PRIVACY.into(),
                    ))
                    .child(page(
                        "sign-in-our-terms",
                        t("Terms").into_owned(),
                        crate::ui::login::auth::flows::TERMS.into(),
                    )),
            );
        let body = v_flex()
            .w_full()
            .gap(px(20.))
            .pt(px(8.))
            .child(both)
            .child(head)
            .child(part(
                t("This lets the developer see:").into_owned(),
                self.wants
                    .scopes
                    .iter()
                    .filter_map(|s| gets(s))
                    .map(|w| t(w).into_owned())
                    .collect(),
            ))
            .child(part(
                t("The developer never gets:").into_owned(),
                vec![t("Your password, your e-mail address or your messages").into_owned()],
            ))
            .child(
                v_flex()
                    .w_full()
                    .gap(px(8.))
                    .child(small().child(says(t(
                        "You can take this back at any time in Settings, Connected apps.",
                    ))))
                    .child(links),
            );
        Frame::new("room-app-sign-in")
            .held(Some(&self.hold))
            .show_close(false)
            .actions_at_end()
            .error(self.error.clone())
            .action(Action::cancel())
            .action(
                Action::new(t("Sign in").into_owned())
                    .loading(self.busy)
                    .on_click(move |window, cx| {
                        let _ = me.update(cx, |this, cx| this.sign_in(window, cx));
                    }),
            )
            .child(body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_is_asked_without_words_for_it() {
        assert!(gets("identify").is_some() && gets("servers.read").is_some());
        for s in ["", "email", "messages.read", "Identify", "bot"] {
            assert_eq!(gets(s), None, "{s}");
        }
    }
}

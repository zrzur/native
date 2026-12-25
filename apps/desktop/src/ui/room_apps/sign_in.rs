//! "Sign in to …": the only way to sign in to an activity. The page asks its
//! library (`authorize`), the app shows this box over the page, and the page
//! gets a code for its own server. Nothing is typed, and nothing the page
//! wrote stands in it but the names the server has of it.

use gpui::{App, AppContext as _, Context, Entity, FontWeight, IntoElement, ParentElement as _, Render, Styled as _, Window, div, px};
use gpui_component::v_flex;
use zrzur_core::room_app::{DataRoomAppAuthorize, RoomAppAuthorized, RoomAppCard};
use zrzur_i18n::{t, t_args};

use super::{apart, cover, error_text, made_by, test_mark};
use crate::state::AppState;
use crate::ui::activity::joined::{self, Here};
use crate::ui::activity::{Reply, SignIn, close_when_over, page_in_front};
use crate::ui::colors;
use crate::ui::dir_text::{name_one, says};
use crate::ui::kit::hrow;
use crate::ui::modals::event_parts;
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
    let Some(here) = joined::here(state, cx).filter(|h| h.room == wants.room && h.session == wants.session) else { return };
    if wants.scopes.is_empty() || wants.scopes.iter().any(|s| gets(s).is_none()) {
        return;
    }
    let Some(api) = state.read(cx).api.clone() else { return };
    let state = state.clone();
    cx.spawn(async move |cx: &mut gpui::AsyncApp| {
        let place = wants.room.clone();
        let Ok(Ok(list)) = crate::runtime::run(async move { api.room_apps(&place).await }).await else { return };
        let Some(app) = list.apps.into_iter().find(|a| a.app_id == wants.app) else { return };
        let _ = cx.update(|cx| {
            // left meanwhile, or the person turned to something else
            if joined::here(&state, cx).as_ref() != Some(&here) || !page_in_front() {
                return;
            }
            let Some(main) = crate::parity::popout::window_of_call(cx) else { return };
            let _ = main.update(cx, |_, window, cx| {
                reply.shown();
                let view = cx.new(|cx| Ask { state, here, app, wants, reply, hold: Hold::default(), _over: close_when_over(window, cx), busy: false, error: None });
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
        let Some(api) = self.state.read(cx).api.clone() else { return };
        if std::mem::replace(&mut self.busy, true) {
            return;
        }
        self.error = None;
        cx.notify();
        let w = self.wants.clone();
        cx.spawn_in(window, async move |this, cx| {
            let data = DataRoomAppAuthorize { session: w.session, scopes: w.scopes, code_challenge: w.challenge, approve: true };
            let r = crate::runtime::run(async move { api.authorize_room_app(&w.room, &w.app, &data).await }).await;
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
        let part = |title: std::borrow::Cow<'static, str>, lines: Vec<String>| {
            v_flex()
                .w_full()
                .gap(px(4.))
                .child(div().w_full().text_size(px(16.)).line_height(px(20.)).font_weight(FontWeight::MEDIUM).text_color(p.fg_primary).child(says(title)))
                .children(lines.into_iter().map(|l| div().w_full().text_size(px(14.)).line_height(px(20.)).text_color(p.fg_secondary).child(says(l))))
        };
        let account = hrow()
            .w_full()
            .gap(px(12.))
            .items_center()
            .child(crate::ui::avatar::avatar(crate::ui::avatar::user_avatar(s, &my, None), 40., &p, None))
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(div().w_full().truncate().text_size(px(15.)).line_height(px(20.)).font_weight(FontWeight::MEDIUM).text_color(p.fg_primary).child(name_one(crate::ui::people::name(s, &my, None))))
                    .child(div().w_full().truncate().text_size(px(13.)).line_height(px(18.)).text_color(p.fg_secondary).child(name_one(format!("\u{2066}@{user}\u{2069}")))),
            );
        let by = hrow().w_full().gap(px(12.)).items_center().child(div().min_w_0().child(says(made_by(&self.app.developer))));
        let by = if self.app.test { by.child(test_mark(&p)) } else { by };
        let body = v_flex()
            .w_full()
            .gap(px(20.))
            .child(cover(s, self.app.cover.as_ref(), &self.app.app_id, event_parts::INNER, 120.).w_full())
            .child(part(t("You sign in as"), vec![]).gap(px(8.)).child(account))
            .child(part(t("It gets"), self.wants.scopes.iter().filter_map(|s| gets(s)).map(|w| t(w).into_owned()).collect()))
            .child(part(t("It never gets"), vec![t("Your password, your e-mail address or your messages").into_owned()]))
            .child(div().w_full().text_size(px(13.)).line_height(px(18.)).text_color(p.fg_secondary).child(says(t("You can take this back at any time in Settings, Connected apps."))));
        Frame::new("room-app-sign-in")
            .held(Some(&self.hold))
            .title(t_args("Sign in to {0}", &[("0", apart(&self.app.name).into())]))
            .description_el(by)
            .show_close(false)
            .actions_at_end()
            .error(self.error.clone())
            .action(Action::cancel())
            .action(Action::new(t("Sign in").into_owned()).loading(self.busy).on_click(move |window, cx| {
                let _ = me.update(cx, |this, cx| this.sign_in(window, cx));
            }))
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

//! An open activity asks for more than the person allowed on its start card
//! (`ZRZUR_ASK_PERMISSIONS`): only what it registered, in its own words, each
//! off at first. Closed in any way but "Save" nothing changes.

use gpui::{
    App, AppContext as _, Context, Entity, FontWeight, IntoElement, ParentElement as _, Render,
    Styled as _, Window, div, px,
};
use gpui_component::v_flex;
use zrzur_core::room_app::{
    DataStartRoomApp, RoomAppAllowed, RoomAppCard, RoomAppPermission, RoomAppPlatform,
    RoomAppStarted,
};
use zrzur_i18n::t;

use super::{error_text, made_by, permission_name};
use crate::state::AppState;
use crate::ui::activity::joined::{self, After, Here};
use crate::ui::activity::{Reply, close_when_over, page_in_front};
use crate::ui::colors;
use crate::ui::dir_text::{says, says_line};
use crate::ui::modals::frame::{self, Action, Frame, Hold};
use crate::ui::settings::parts;

struct Ask {
    state: Entity<AppState>,
    /// the box is good for this only
    here: Here,
    app: RoomAppCard,
    /// allowed before; stays
    allowed: Vec<RoomAppPermission>,
    asks: Vec<(RoomAppPermission, bool)>,
    reply: Reply<Vec<String>>,
    hold: Hold,
    _over: Option<gpui::Subscription>,
    busy: bool,
    error: Option<String>,
}

/// The word of the page for a permission
fn word(p: &RoomAppPermission) -> Option<String> {
    serde_json::to_value(p).ok()?.as_str().map(str::to_owned)
}

/// What the page wants and may ask for: registered and not allowed yet
fn open_questions(
    app: &RoomAppCard,
    allowed: &[RoomAppPermission],
    wanted: &[String],
) -> Vec<(RoomAppPermission, bool)> {
    app.permissions
        .iter()
        .map(|a| a.id)
        .filter(|p| !allowed.contains(p) && word(p).is_some_and(|w| wanted.contains(&w)))
        .map(|p| (p, false))
        .collect()
}

/// `reply` gets all the person allows now
pub fn ask(
    state: &Entity<AppState>,
    room: &str,
    app: &str,
    session: &str,
    wanted: Vec<String>,
    mut reply: Reply<Vec<String>>,
    cx: &mut App,
) {
    let Some(here) = joined::here(state, cx).filter(|h| h.room == room && h.session == session)
    else {
        return;
    };
    let Some(api) = state.read(cx).api.clone() else {
        return;
    };
    let (state, room, app) = (state.clone(), room.to_owned(), app.to_owned());
    cx.spawn(async move |cx: &mut gpui::AsyncApp| {
        let place = room.clone();
        let got = crate::runtime::run(async move {
            Ok::<_, zrzur_core::ApiError>((
                api.room_apps(&place).await?,
                api.allowed_room_apps().await?,
            ))
        })
        .await;
        let Ok(Ok((list, known))) = got else { return };
        let Some(app) = list.apps.into_iter().find(|a| a.app_id == app) else {
            return;
        };
        let allowed = RoomAppAllowed::of(known, &app, here.test)
            .map(|k| k.allowed)
            .unwrap_or_default();
        let asks = open_questions(&app, &allowed, &wanted);
        let _ = cx.update(|cx| {
            // left meanwhile, or the person turned to something else
            if asks.is_empty()
                || joined::here(&state, cx).as_ref() != Some(&here)
                || !page_in_front()
            {
                return;
            }
            let Some(main) = crate::parity::popout::window_of_call(cx) else {
                return;
            };
            let _ = main.update(cx, |_, window, cx| {
                reply.shown();
                let view = cx.new(|cx| Ask {
                    state,
                    here,
                    app,
                    allowed,
                    asks,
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
    /// `allow <n>`, `save`
    fn dev(&mut self, cmd: &str, arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            "allow" => arg
                .parse::<usize>()
                .ok()
                .and_then(|i| self.asks.get_mut(i))
                .into_iter()
                .for_each(|a| a.1 = !a.1),
            "save" => self.save(window, cx),
            _ => {}
        }
        cx.notify();
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.hold.ready(window) || !self.asks.iter().any(|a| a.1) {
            return;
        }
        // sent for one that is over it would take the person into it again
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
        let more = self.asks.iter().filter(|a| a.1).map(|a| a.0);
        let consents = self
            .allowed
            .iter()
            .copied()
            .chain(more)
            .filter(|p| self.app.permissions.iter().any(|a| a.id == *p))
            .collect();
        // `join`: never starts one that ended meanwhile
        let data = DataStartRoomApp {
            consents: Some(consents),
            join: Some(self.here.session.clone()),
            platform: Some(RoomAppPlatform::Desktop),
            lang: Some(zrzur_i18n::locale().code().to_owned()),
            test: self.here.test,
            ..Default::default()
        };
        let (state, here, id) = (
            self.state.clone(),
            self.here.clone(),
            self.app.app_id.clone(),
        );
        // runs on when the box is closed: the answer still has to be looked at
        cx.spawn_in(window, async move |this, cx| {
            let (sender, room) = (api.clone(), here.room.clone());
            let r =
                crate::runtime::run(async move { sender.start_room_app(&room, &id, &data).await })
                    .await;
            let now = cx.update(|_, cx| joined::here(&state, cx)).ok().flatten();
            let asked_again = matches!(r, Ok(Ok(RoomAppStarted::ConsentNeeded { .. })));
            match joined::after(&here, now.as_ref()) {
                After::Same => {}
                // with an error it may have been done all the same
                After::Leave if !asked_again => {
                    let room = here.room.clone();
                    let _ =
                        crate::runtime::run(async move { api.leave_room_activity(&room).await })
                            .await;
                    return;
                }
                _ => return,
            }
            let _ = this.update_in(cx, |this, window, cx| match r {
                Ok(Ok(RoomAppStarted::Opened(o))) => {
                    this.reply.yes(o.allowed.iter().filter_map(word).collect());
                    frame::close(window, cx);
                }
                // its developer changed what it asks for: the next start asks
                Ok(Ok(RoomAppStarted::ConsentNeeded { .. })) => frame::close(window, cx),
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
        let mut list = parts::untitled();
        for (i, (what, on)) in self.asks.iter().enumerate() {
            let reason = self
                .app
                .permissions
                .iter()
                .find(|x| x.id == *what)
                .map(|x| x.reason.clone())
                .unwrap_or_default();
            let me = me.clone();
            list = list.row(
                parts::row(("room-app-more", i), permission_name(*what))
                    // the developer's words, in quotation marks
                    .description(says_line(format!("“{reason}”")))
                    .control(parts::toggle(
                        &p,
                        ("room-app-more-toggle", i),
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
        Frame::new("room-app-more")
            .held(Some(&self.hold))
            .title(self.app.name.clone())
            .description(made_by(&self.app.developer))
            .show_close(false)
            .actions_at_end()
            .error(self.error.clone())
            .action(Action::cancel())
            .action(
                Action::new(t("Save").into_owned())
                    .loading(self.busy)
                    .disabled(!self.asks.iter().any(|a| a.1))
                    .on_click(move |window, cx| {
                        let _ = me.update(cx, |this, cx| this.save(window, cx));
                    }),
            )
            .child(
                v_flex()
                    .w_full()
                    .gap(px(8.))
                    .child(
                        div()
                            .w_full()
                            .text_size(px(16.))
                            .line_height(px(20.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(p.fg_primary)
                            .child(says(t("It also asks for"))),
                    )
                    .child(list.render(&p)),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_is_registered_and_new_is_asked() {
        use RoomAppPermission::*;
        let app: RoomAppCard = serde_json::from_value(serde_json::json!({
            "app_id": "a", "name": "Draw", "developer": "S", "description": "", "max_people": 8, "platforms": ["desktop"], "orientation": "any", "age": "all",
            "permissions": [{"id": "voice.read", "reason": "x"}, {"id": "place.read", "reason": "y"}], "test": false, "installed": true
        }))
        .unwrap();
        let all = ["voice.read", "place.read", "presence.write"].map(str::to_owned);
        assert_eq!(
            open_questions(&app, &[], &all),
            [(VoiceRead, false), (PlaceRead, false)]
        );
        assert_eq!(
            open_questions(&app, &[VoiceRead], &all),
            [(PlaceRead, false)]
        );
        assert_eq!(open_questions(&app, &[VoiceRead], &all[..1]), []);
    }
}

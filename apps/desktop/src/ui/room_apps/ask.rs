//! An open activity asks for more than the person allowed on its start card
//! (`ZRZUR_ASK_PERMISSIONS`): only what it registered, in its own words, each
//! off at first. Closed in any way but "Save" nothing changes.

use futures::channel::oneshot::Sender;
use gpui::{App, AppContext as _, Context, Entity, FontWeight, IntoElement, ParentElement as _, Render, Styled as _, Window, div, px};
use gpui_component::v_flex;
use zrzur_core::room_app::{DataStartRoomApp, RoomAppCard, RoomAppPermission, RoomAppPlatform, RoomAppStarted};
use zrzur_i18n::t;

use super::{call, made_by, permission_name};
use crate::state::AppState;
use crate::ui::activity::joined;
use crate::ui::colors;
use crate::ui::dir_text::{says, says_line};
use crate::ui::modals::frame::{self, Action, Frame};
use crate::ui::settings::parts;

struct Ask {
    state: Entity<AppState>,
    room: String,
    session: String,
    app: RoomAppCard,
    /// allowed before; stays
    allowed: Vec<RoomAppPermission>,
    asks: Vec<(RoomAppPermission, bool)>,
    tell: Option<Sender<Vec<String>>>,
    busy: bool,
    error: Option<String>,
}

/// The word of the page for a permission
fn word(p: &RoomAppPermission) -> Option<String> {
    serde_json::to_value(p).ok()?.as_str().map(str::to_owned)
}

/// What the page wants and may ask for: registered and not allowed yet
fn open_questions(app: &RoomAppCard, allowed: &[RoomAppPermission], wanted: &[String]) -> Vec<(RoomAppPermission, bool)> {
    app.permissions.iter().map(|a| a.id).filter(|p| !allowed.contains(p) && word(p).is_some_and(|w| wanted.contains(&w))).map(|p| (p, false)).collect()
}

/// `tell` gets all the person allows now; dropped, nothing changed
pub fn ask(state: &Entity<AppState>, room: &str, app: &str, session: &str, wanted: Vec<String>, tell: Sender<Vec<String>>, cx: &mut App) {
    let Some(api) = state.read(cx).api.clone() else { return };
    let (state, room, app, session) = (state.clone(), room.to_owned(), app.to_owned(), session.to_owned());
    cx.spawn(async move |cx: &mut gpui::AsyncApp| {
        let place = room.clone();
        let got = crate::runtime::run(async move { Ok::<_, zrzur_core::ApiError>((api.room_apps(&place).await?, api.allowed_room_apps().await?)) }).await;
        let Ok(Ok((list, known))) = got else { return };
        let Some(app) = list.apps.into_iter().find(|a| a.app_id == app) else { return };
        let allowed = known.into_iter().find(|k| k.app_id == app.app_id).map(|k| k.allowed).unwrap_or_default();
        let asks = open_questions(&app, &allowed, &wanted);
        let _ = cx.update(|cx| {
            // left meanwhile
            if asks.is_empty() || !joined::inside() || joined::running(&room).is_none_or(|r| r.1 != session) {
                return;
            }
            let Some(main) = crate::parity::popout::window_of_call(cx) else { return };
            let _ = main.update(cx, |_, window, cx| {
                let view = cx.new(|_| Ask { state, room, session, app, allowed, asks, tell: Some(tell), busy: false, error: None });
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
            "allow" => arg.parse::<usize>().ok().and_then(|i| self.asks.get_mut(i)).into_iter().for_each(|a| a.1 = !a.1),
            "save" => self.save(window, cx),
            _ => {}
        }
        cx.notify();
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.asks.iter().any(|a| a.1) || std::mem::replace(&mut self.busy, true) {
            return;
        }
        self.error = None;
        cx.notify();
        let more = self.asks.iter().filter(|a| a.1).map(|a| a.0);
        let consents = self.allowed.iter().copied().chain(more).filter(|p| self.app.permissions.iter().any(|a| a.id == *p)).collect();
        // `join`: never starts one that ended meanwhile
        let data = DataStartRoomApp {
            consents: Some(consents),
            join: Some(self.session.clone()),
            platform: Some(RoomAppPlatform::Desktop),
            lang: Some(zrzur_i18n::locale().code().to_owned()),
        };
        let (room, id) = (self.room.clone(), self.app.app_id.clone());
        call(
            &self.state.clone(),
            window,
            cx,
            move |api| async move { api.start_room_app(&room, &id, &data).await },
            |this, r, window, cx| match r {
                Ok(RoomAppStarted::Opened(o)) => {
                    if let Some(tell) = this.tell.take() {
                        let _ = tell.send(o.allowed.iter().filter_map(word).collect());
                    }
                    frame::close(window, cx);
                }
                // its developer changed what it asks for: the next start asks
                Ok(RoomAppStarted::ConsentNeeded { .. }) => frame::close(window, cx),
                Err((e, _)) => {
                    this.busy = false;
                    this.error = Some(e);
                    cx.notify();
                }
            },
        );
    }
}

impl Render for Ask {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let me = cx.weak_entity();
        let mut list = parts::untitled();
        for (i, (what, on)) in self.asks.iter().enumerate() {
            let reason = self.app.permissions.iter().find(|x| x.id == *what).map(|x| x.reason.clone()).unwrap_or_default();
            let me = me.clone();
            list = list.row(
                parts::row(("room-app-more", i), permission_name(*what))
                    // the developer's words, in quotation marks
                    .description(says_line(format!("“{reason}”")))
                    .control(parts::toggle(&p, ("room-app-more-toggle", i), *on, move |v, _, cx| {
                        let _ = me.update(cx, |this, cx| {
                            this.asks[i].1 = v;
                            cx.notify();
                        });
                    })),
            );
        }
        Frame::new("room-app-more")
            .title(self.app.name.clone())
            .description(made_by(&self.app.developer))
            .show_close(false)
            .actions_at_end()
            .error(self.error.clone())
            .action(Action::cancel())
            .action(Action::new(t("Save").into_owned()).loading(self.busy).disabled(!self.asks.iter().any(|a| a.1)).on_click(move |window, cx| {
                let _ = me.update(cx, |this, cx| this.save(window, cx));
            }))
            .child(v_flex().w_full().gap(px(8.)).child(div().w_full().text_size(px(16.)).line_height(px(20.)).font_weight(FontWeight::MEDIUM).text_color(p.fg_primary).child(says(t("It also asks for")))).child(list.render(&p)))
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
        assert_eq!(open_questions(&app, &[], &all), [(VoiceRead, false), (PlaceRead, false)]);
        assert_eq!(open_questions(&app, &[VoiceRead], &all), [(PlaceRead, false)]);
        assert_eq!(open_questions(&app, &[VoiceRead], &all[..1]), []);
    }
}

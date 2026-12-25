//! The box "Activities" of a voice room: our own first, then those of bots,
//! a search, and Play. It asks the server once, when it opens.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _, Render, SharedString, StatefulInteractiveElement as _,
    Styled as _, Window, div, px,
};
use gpui_component::input::{InputEvent, InputState};
use gpui_component::v_flex;
use serde_json::Value;
use zrzur_core::room_app::{DataStartRoomApp, RoomAppCard, RoomAppList, RoomAppPlatform};
use zrzur_i18n::{t, t_args};

use super::{SIGN, apart, call, link, people, room_allows, small_cover, start, test_mark};
use crate::state::{AppState, Route};
use crate::theme::Palette;
use crate::ui::colors;
use crate::ui::activity::joined;
use crate::ui::dir_text::{name_one, says, says_one};
use crate::ui::kit::hrow;
use crate::ui::modals::frame::{self, Action, Frame};
use crate::ui::modals::{event_parts, kit};
use crate::ui::settings::parts;

/// The list scrolls by itself from here on: five rows
const LIST: f32 = 5. * 76.;

pub struct Picker {
    state: Entity<AppState>,
    room: String,
    list: RoomAppList,
    /// answers still on their way
    waits: usize,
    search: Entity<InputState>,
    chosen: Option<String>,
    busy: bool,
    error: Option<String>,
}

/// "Activities": what may be opened in this voice room
pub fn open_picker(state: &Entity<AppState>, room: &str, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| Picker::new(state.clone(), room.to_owned(), window, cx));
    frame::open(window, cx, frame::CARD, false, view.clone());
    crate::ui::modals::dev_view(cx, &view, Picker::dev);
}

/// What runs in the room: the bot (or `watch`, `draw`, our own), its session
/// and how many people
pub(super) fn running(list: &RoomAppList) -> Option<(String, String, usize)> {
    let a = list.activity.as_ref()?;
    let app = match a.get("app").and_then(|x| x.get("app_id")) {
        Some(id) => id.as_str()?,
        None => a.get("kind")?.as_str()?,
    };
    let people = a.get("people").and_then(Value::as_array).map_or(0, Vec::len);
    Some((app.to_owned(), a.get("_id")?.as_str()?.to_owned(), people))
}

/// Those with the words in their name, developer or line; the one that runs
/// comes first, else the server's order stays
pub(super) fn found<'a>(list: &'a RoomAppList, words: &str) -> Vec<&'a RoomAppCard> {
    let words = words.trim().to_lowercase();
    let run = running(list).map(|r| r.0);
    let mut out: Vec<_> = list
        .apps
        .iter()
        // another platform's cannot be opened on this one
        .filter(|a| a.platforms.is_empty() || a.platforms.contains(&RoomAppPlatform::Desktop))
        .filter(|a| words.is_empty() || [&a.name, &a.developer, &a.description].iter().any(|s| s.to_lowercase().contains(&words)))
        .collect();
    out.sort_by_key(|a| Some(&a.app_id) != run.as_ref());
    out
}

impl Picker {
    fn new(state: Entity<AppState>, room: String, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(t("Search activities").into_owned()));
        cx.subscribe(&search, |_, _, e: &InputEvent, cx| {
            if matches!(e, InputEvent::Change) {
                cx.notify();
            }
        })
        .detach();
        let mut this = Self { state, room, list: RoomAppList::default(), waits: 0, search, chosen: None, busy: false, error: None };
        this.load(window, cx);
        // what runs in the room may change while the box is open
        if let Some(call) = crate::voice::get(cx) {
            cx.observe(&call, |_, _, cx| cx.notify()).detach();
        }
        this
    }

    /// What runs in the room: its id here, session and people
    fn runs(&self) -> Option<(String, String, usize)> {
        joined::running(&self.room).or_else(|| running(&self.list))
    }

    fn load(&mut self, window: &Window, cx: &mut Context<Self>) {
        #[cfg(debug_assertions)]
        if let Some(l) = super::dev::list() {
            self.take(l);
            return;
        }
        let (bots, own) = {
            let s = self.state.read(cx);
            (room_allows(s, &self.room), joined::may_run(s, &self.room) && joined::offers(&self.room).is_none())
        };
        self.waits = usize::from(bots) + usize::from(own);
        if own {
            let (room, since) = (self.room.clone(), std::time::Instant::now());
            call(
                &self.state.clone(),
                window,
                cx,
                move |api| async move { api.room_activity(&room).await },
                move |this: &mut Self, r, _, cx| {
                    this.waits -= 1;
                    match r {
                        Ok(info) => {
                            let (st, room) = (this.state.clone(), this.room.clone());
                            joined::learn(&st, &room, info, since.elapsed().as_millis() as u64, cx);
                            this.chosen = this.chosen.take().or_else(|| this.runs().map(|r| r.0));
                        }
                        Err((e, _)) => this.error = Some(e),
                    }
                    cx.notify();
                },
            );
        }
        self.chosen = self.runs().map(|r| r.0);
        if !bots {
            return;
        }
        let room = self.room.clone();
        call(
            &self.state.clone(),
            window,
            cx,
            move |api| async move { api.room_apps(&room).await },
            |this: &mut Self, r, _, cx| {
                this.waits -= 1;
                match r {
                    Ok(l) => this.take(l),
                    Err((e, _)) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }

    fn take(&mut self, l: RoomAppList) {
        self.list = l;
        self.chosen = self.chosen.take().or_else(|| self.runs().map(|r| r.0));
    }

    /// `pick <n>`, `search <words>`, `play`
    fn dev(&mut self, cmd: &str, arg: &str, window: &mut Window, cx: &mut Context<Self>) {
        match cmd {
            "pick" => {
                self.chosen = match arg.parse::<usize>() {
                    Ok(i) => found(&self.list, "").get(i).map(|a| a.app_id.clone()),
                    Err(_) => Some(arg.to_owned()),
                };
            }
            "search" => self.search.update(cx, |s, cx| s.set_value(arg.to_owned(), window, cx)),
            "play" => self.play(window, cx),
            _ => {}
        }
        cx.notify();
    }

    fn play(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(chosen) = self.chosen.clone().filter(|_| !self.busy) else { return };
        if link::own_activities(&self.room).iter().any(|o| o.id == chosen) {
            frame::close(window, cx);
            return link::start_own(&self.state, &chosen, cx);
        }
        let Some(app) = self.list.apps.iter().find(|a| a.app_id == chosen).cloned() else { return };
        let join = self.runs().filter(|r| r.0 == chosen).map(|r| r.1);
        #[cfg(debug_assertions)]
        if super::dev::on() {
            let (st, room) = (self.state.clone(), self.room.clone());
            frame::close(window, cx);
            cx.defer_in(window, move |_, window, cx| start::open_card(&st, &room, app, None, &[], join, window, cx));
            return;
        }
        self.busy = true;
        self.error = None;
        cx.notify();
        let data = DataStartRoomApp { consents: None, join, platform: Some(RoomAppPlatform::Desktop), lang: Some(zrzur_i18n::locale().code().to_owned()) };
        start::play(&self.state.clone(), &self.room, &app, data, window, cx, |this, e, cx| {
            this.busy = false;
            this.error = Some(e);
            cx.notify();
        });
    }

    fn line(&self, id: String, p: &Palette, off: bool, picture: AnyElement, name: String, below: String, whole: bool, after: Option<AnyElement>, cx: &mut Context<Self>) -> AnyElement {
        let on = self.chosen.as_deref() == Some(id.as_str());
        let (hover, me, pick) = (parts::field_border_hover(), cx.entity().downgrade(), id.clone());
        hrow()
            .id(SharedString::from(format!("room-app-{id}")))
            .role(gpui::Role::RadioButton)
            .aria_label(name.clone())
            .w_full()
            .when(whole, |d| d.min_h(px(68.)).py(px(10.)))
            .when(!whole, |d| d.h(px(68.)))
            .px(px(12.))
            .gap(px(12.))
            .items_center()
            .rounded(px(crate::ui::kit::shape::field()))
            .bg(p.field)
            .border_1()
            .border_color(if on { p.accent } else { parts::field_border() })
            .when(off, |d| d.opacity(0.6))
            .when(!off, |d| {
                d.cursor_pointer().when(!on, |d| d.hover(move |d| d.border_color(hover))).on_click(move |_, _, cx| {
                    let _ = me.update(cx, |this, cx| {
                        this.chosen = Some(pick.clone());
                        cx.notify();
                    });
                })
            })
            .child(picture)
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(div().w_full().truncate().text_size(px(15.)).line_height(px(20.)).font_weight(FontWeight::MEDIUM).text_color(p.fg_primary).child(name_one(name)))
                    .child({
                        let d = div().w_full().text_size(px(13.)).line_height(px(18.)).text_color(p.fg_secondary);
                        if whole { d.child(says(below)) } else { d.truncate().child(says_one(below)) }
                    }),
            )
            .children(after)
            .into_any_element()
    }
}

impl Render for Picker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = colors(cx);
        let me = cx.entity().downgrade();
        let words = self.search.read(cx).value().to_string();
        let own: Vec<_> = link::own_activities(&self.room);
        let (apps, run) = (found(&self.list, &words).into_iter().cloned().collect::<Vec<_>>(), self.runs());
        let any = !own.is_empty() || !self.list.apps.is_empty();
        let frame = Frame::new("room-apps").title(t("Activities").into_owned()).show_close(false).actions_at_end().error(self.error.clone());
        // on its way, or it could not be read (the frame says why)
        if self.waits > 0 || (!any && self.error.is_some()) {
            return frame.action(Action::close()).child(div().w_full().h(px(76.)).when(self.waits > 0, |d| {
                d.flex().items_center().justify_center().child(frame::spinner(p.fg_secondary, "room-apps-wait"))
            }));
        }
        if !any {
            return self.empty(frame.action(Action::close()), &p, cx);
        }
        let mut list = v_flex().w_full().gap(px(8.));
        let shown = own.iter().filter(|o| words.trim().is_empty() || o.name.to_lowercase().contains(&words.trim().to_lowercase()));
        let mut none = !words.trim().is_empty() && apps.is_empty();
        for o in shown {
            none = false;
            let mine = run.as_ref().filter(|r| r.0 == o.id);
            let below = mine.map_or_else(|| o.line.clone(), |r| t_args("{0} playing now", &[("0", (r.2 as i64).into())]));
            let sign = div().flex_none().w(px(78.)).flex().justify_center().child(crate::ui::kit::icon(o.sign, 24., p.fg_primary)).into_any_element();
            list = list.child(self.line(o.id.into(), &p, run.is_some() && mine.is_none(), sign, o.name.clone(), below, true, None, cx));
        }
        for a in apps {
            let mine = run.as_ref().filter(|r| r.0 == a.app_id);
            let picture = small_cover(self.state.read(cx), a.cover.as_ref(), &a.app_id, &p);
            let below = match mine {
                Some((_, _, n)) => t_args("{0} playing now", &[("0", (*n as i64).into())]),
                None if a.description.is_empty() => people(a.max_people),
                None => format!("{} · {}", people(a.max_people), apart(&a.description)),
            };
            // one at a time in a room
            let off = run.is_some() && mine.is_none();
            let after = a.test.then(|| test_mark(&p));
            list = list.child(self.line(a.app_id.clone(), &p, off, picture, a.name.clone(), below, false, after, cx));
        }
        if none {
            list = list.child(event_parts::hint(&p, t("Nothing found").into_owned()));
        }
        let joins = run.is_some_and(|r| self.chosen.as_deref() == Some(r.0.as_str()));
        // "Play" fits no video
        let word = if joins { t("Join") } else if own.iter().any(|o| self.chosen.as_deref() == Some(o.id)) { t("Start") } else { super::play() };
        // two of our own need no search
        let search = !self.list.apps.is_empty();
        frame
            .action(Action::cancel())
            .action(Action::new(word.into_owned()).disabled(self.chosen.is_none()).loading(self.busy).on_click(move |window, cx| {
                let _ = me.update(cx, |this, cx| this.play(window, cx));
            }))
            .child(
                v_flex()
                    .w_full()
                    .gap(px(12.))
                    .when(search, |d| d.child(kit::field("room-apps-search", &self.search).prefix(crate::ui::kit::icon("magnifying-glass", 16., p.fg_muted)).render(window, cx)))
                    .child(event_parts::own_list("room-apps-list", LIST, list)),
            )
    }
}

impl Picker {
    fn empty(&self, frame: Frame, p: &Palette, cx: &mut Context<Self>) -> Frame {
        let s = self.state.read(cx);
        let may_add = match s.store.channels.get(&self.room) {
            Some(zrzur_core::models::Channel::TextChannel { server, .. }) => {
                crate::ui::settings::server::layout::have(s, server, crate::ui::settings::server::layout::bits::MANAGE_SERVER)
            }
            _ => false,
        };
        let st = self.state.clone();
        frame
            .when(may_add, |f| {
                f.action(Action::new(t("Find activities").into_owned()).on_click(move |window, cx| {
                    frame::close(window, cx);
                    crate::ui::discover::open_on(cx, crate::ui::discover::Tab::Bots);
                    st.update(cx, |s, cx| s.navigate(Route::Discover, cx));
                }))
            })
            .child(
                v_flex()
                    .w_full()
                    .py(px(24.))
                    .gap(px(12.))
                    .items_center()
                    .child(crate::ui::kit::icon(SIGN, 40., p.fg_muted))
                    .child(div().text_size(px(16.)).line_height(px(22.)).font_weight(FontWeight::MEDIUM).text_color(p.fg_primary).child(says_one(t("No activities on this server yet")))),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn list() -> RoomAppList {
        serde_json::from_value(json!({"enabled": true, "apps": [
            {"app_id": "A", "name": "Draw", "developer": "Bird Games", "platforms": ["desktop"]},
            {"app_id": "B", "name": "Chess", "developer": "Sam", "platforms": ["desktop", "phone"]},
            {"app_id": "C", "name": "Only phones", "platforms": ["phone"]}
        ], "activity": {"_id": "S", "kind": "app", "people": ["u", "v"], "app": {"app_id": "B"}}}))
        .unwrap()
    }

    #[test]
    fn what_runs_comes_first() {
        let l = list();
        assert_eq!(running(&l), Some(("B".into(), "S".into(), 2)));
        let ids: Vec<_> = found(&l, "").iter().map(|a| a.app_id.clone()).collect();
        assert_eq!(ids, ["B", "A"]);
        assert_eq!(found(&l, " BIRD ").len(), 1);
        // one of our own counts too: one at a time in a room
        let own = RoomAppList { activity: Some(json!({"_id": "S", "kind": "watch"})), ..l };
        assert_eq!(running(&own), Some(("watch".into(), "S".into(), 0)));
    }
}

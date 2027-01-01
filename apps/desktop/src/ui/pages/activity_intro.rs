//! (lane pagesx) `components/client/ActivityIntro.tsx`: activity sharing is
//! off for everyone until the person turns it on (legal RP-01). Once, after
//! the server turns the feature on, this asks: two buttons of the same
//! weight. "Not now" only notes that the question was seen; it turns
//! nothing on. Settings → Activity changes it at any time.

use std::sync::atomic::{AtomicBool, Ordering};

use gpui::{
    App, AppContext as _, Context, Entity, IntoElement, ParentElement as _, Render, Window,
};
use serde_json::{Value, json};
use zrzur_i18n::{t, t_ctx};
use zrzur_logic::client::activity_intro_rule::{IntroPrivacy, should_ask_about_activity};

use crate::state::AppState;
use crate::ui::modals::frame::{self, Action, ActionVariant, Frame, Size};

/// asked once per start of the app at most
static CHECKED: AtomicBool = AtomicBool::new(false);

/// After sign-in: fetch the privacy answer and ask if the rule says so.
pub fn maybe_open(state: &Entity<AppState>, window: &mut Window, cx: &mut App) {
    let enabled = state
        .read(cx)
        .config
        .as_ref()
        .is_some_and(|c| c.feature("rich_presence"));
    if !enabled || CHECKED.swap(true, Ordering::Relaxed) {
        return;
    }
    let Some(api) = state.read(cx).api.clone() else {
        return;
    };
    let st = state.clone();
    let handle = window.window_handle();
    cx.spawn(async move |cx: &mut gpui::AsyncApp| {
        let r = crate::runtime::run(async move { api.privacy_get().await }).await;
        let Ok(Ok(v)) = r else { return };
        let privacy: Option<IntroPrivacy> = serde_json::from_value(v).ok();
        if should_ask_about_activity(privacy.as_ref()) {
            let _ = handle.update(cx, |_, window, cx| open(&st, window, cx));
        }
    })
    .detach();
}

/// The question itself (development command `activity-intro`).
pub fn open(state: &Entity<AppState>, window: &mut Window, cx: &mut App) -> Entity<ActivityIntro> {
    let view = cx.new(|_| ActivityIntro {
        state: state.clone(),
        busy: false,
        error: None,
    });
    // (lane overlay) Escape is the web Dialog's `onClose`: "Not now", so the
    // question is noted as seen and does not come back
    let st = state.clone();
    frame::open_dismissable(window, cx, Size::Sm, false, view.clone(), move |_, cx| {
        let Some(api) = st.read(cx).api.clone() else {
            return;
        };
        cx.spawn(async move |_: &mut gpui::AsyncApp| {
            let body = json!({ "activity_intro_seen": true });
            let _ = crate::runtime::run(async move { api.privacy_edit(body).await }).await;
        })
        .detach();
    });
    view
}

pub struct ActivityIntro {
    state: Entity<AppState>,
    busy: bool,
    error: Option<String>,
}

impl ActivityIntro {
    fn answer(&mut self, turn_on: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.busy = true;
        self.error = None;
        cx.notify();
        let body = if turn_on {
            json!({ "share_activity": true, "activity_intro_seen": true })
        } else {
            json!({ "activity_intro_seen": true })
        };
        crate::ui::modals::call(
            &self.state,
            window,
            cx,
            move |api| async move { api.privacy_edit(body).await },
            move |this: &mut Self, r, window, cx| {
                this.busy = false;
                match r {
                    Ok(after) => {
                        // (lane overlay) `setActivitySharing(after.share_activity === true)`:
                        // detection starts now, not at the next start
                        let on = after.get("share_activity").and_then(Value::as_bool) == Some(true);
                        if let Some(a) = crate::overlay::activity::get(cx) {
                            a.update(cx, |a, cx| a.set_sharing(Some(on), cx));
                        }
                        frame::close(window, cx)
                    }
                    // "Not now" never keeps the person here
                    Err(_) if !turn_on => frame::close(window, cx),
                    Err(e) => this.error = Some(e),
                }
                cx.notify();
            },
        );
    }
}

impl Render for ActivityIntro {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (w1, w2) = (cx.entity().downgrade(), cx.entity().downgrade());
        Frame::new("activity-intro")
            .title(t("Show what you are playing?").into_owned())
            .show_close(false)
            .error(self.error.clone())
            .action(
                Action::new(t_ctx("activity", "Not now").into_owned())
                    .variant(ActionVariant::Secondary)
                    .disabled(self.busy)
                    .on_click(move |window, cx| {
                        let _ = w1.update(cx, |v, cx| v.answer(false, window, cx));
                    }),
            )
            .action(
                Action::new(t_ctx("activity", "Turn on").into_owned())
                    .variant(ActionVariant::Secondary)
                    .disabled(self.busy)
                    .on_click(move |window, cx| {
                        let _ = w2.update(cx, |v, cx| v.answer(true, window, cx));
                    }),
            )
            .child(frame::text(
                t("Friends and people in your servers would see the game or app you are using. It stays off until you choose.")
                    .into_owned(),
            ))
    }
}

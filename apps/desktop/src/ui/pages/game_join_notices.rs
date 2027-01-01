//! (lane pagesx) `components/client/GameJoinNotices.tsx`: Ask to Join
//! (P7-08), the notices. Someone asks to join your game (Accept; it goes by
//! itself when the request expires), and the answer to your own request.
//! Nothing is kept: the server holds a request for two minutes. The desktop
//! app has no game bridge yet (`desktopActivity().join`), so an accepted
//! join says to start the game and join through its friends list, as the
//! web does when the bridge cannot.

use std::time::Duration;

use gpui::{App, AsyncApp, Entity};
use serde_json::Value;
use zrzur_core::types::EventV1;
use zrzur_i18n::{t, t_args};

use crate::state::AppState;
use crate::ui::kit::snackbar::{SnackbarItem, Snackbars};

fn name(state: &Entity<AppState>, user: &str, cx: &App) -> String {
    let s = state.read(cx);
    match s.store.user(user) {
        Some(_) => crate::ui::people::name_in(&s.store, user, None),
        None => t("Someone").into_owned(),
    }
}

/// Called for every gateway event (state.rs).
pub fn on_gateway(event: &EventV1, state: &Entity<AppState>, cx: &mut App) {
    match event {
        EventV1::GameJoinRequest(request) => {
            let v = serde_json::to_value(request).unwrap_or_default();
            let s = |k: &str| {
                v.get(k)
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned()
            };
            let (id, user) = (s("_id"), s("user"));
            let game = v
                .pointer("/game/name")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let left = chrono::DateTime::parse_from_rfc3339(&s("expires_at"))
                .map(|at| {
                    (at.timestamp_millis() - chrono::Utc::now().timestamp_millis()).max(0) as u64
                })
                .unwrap_or(0);
            let message = crate::ui::tf(
                "{0} asks to join your game {1}",
                &[crate::ui::arg(name(state, &user, cx)), crate::ui::arg(game)],
            );
            let st = state.clone();
            let item = SnackbarItem::new(message).closeable().action(
                t("Accept").into_owned(),
                move |_, cx| {
                    let Some(api) = st.read(cx).api.clone() else {
                        return;
                    };
                    let rid = id.clone();
                    cx.spawn(async move |cx: &mut AsyncApp| {
                        let r = crate::runtime::run(async move {
                            api.accept_game_invite_request(&rid).await
                        })
                        .await;
                        let ok = matches!(r, Ok(Ok(_)) | Ok(Err(zrzur_core::ApiError::Decode(_))));
                        if !ok {
                            cx.update(|cx| {
                                Snackbars::show(
                                    SnackbarItem::new(
                                        t("The request expired before your answer.").into_owned(),
                                    ),
                                    cx,
                                );
                            });
                        }
                    })
                    .detach();
                },
            );
            let id = Snackbars::show(item, cx);
            // an expired request is no longer yours to answer
            cx.spawn(async move |cx: &mut AsyncApp| {
                cx.background_executor()
                    .timer(Duration::from_millis(left))
                    .await;
                cx.update(|cx| Snackbars::dismiss(id, cx));
            })
            .detach();
        }
        EventV1::GameJoinAnswer { accepted, join, .. } => {
            let message = match join {
                Some(join) if *accepted => {
                    let v = serde_json::to_value(join).unwrap_or_default();
                    let game = v
                        .pointer("/game/name")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned();
                    t_args(
                        "You're in. Start {game} and join through its friends list.",
                        &[("game", game.into())],
                    )
                }
                _ => t("Your request to join was declined.").into_owned(),
            };
            Snackbars::show(SnackbarItem::new(message), cx);
        }
        _ => {}
    }
}

//! Dev commands of lane msgx (`ZRZUR_DEV_COMMANDS`), for checking the
//! message pieces in a running app:
//!
//! - `msgx-open`: the first text channel of the first server
//! - `msgx-gif`, `msgx-sticker`: the media picker on that side
//! - `msgx-rec`: the voice recorder; `msgx-close`: close picker + recorder
//! - `msgx-type <text>`: put text in the message box (autocomplete)
//! - `msgx-block|msgx-unblock|msgx-ignore <username>`: for the folds
//! - `msgx-rec-send`, `msgx-play [video|audio]`, `msgx-volume [0..1]`, `msgx-channels <n>`, `msgx-goto <name>`, `msgx-sticker-post <file>`, `msgx-mention <user> [text]`, `msgx-callout-click`, `msgx-drop-channels`
//!
//! In the chat (ChatView::dev): `reply-last [off]`, `attach <path>` (the
//! drop), `submit`.

use gpui::{App, Entity};
use zrzur_core::models as v0;

use crate::state::{AppState, Route};

pub fn dev(state: &Entity<AppState>, cmd: &str, rest: &str, cx: &mut App) {
    match cmd {
        "msgx-open" => {
            let target = {
                let s = state.read(cx);
                let mut servers: Vec<&v0::Server> = s.store.servers.values().collect();
                servers.sort_by(|a, b| a.id.cmp(&b.id));
                servers.iter().find_map(|sv| {
                    sv.channels
                        .iter()
                        .find(|c| {
                            matches!(
                                s.store.channels.get(*c),
                                Some(v0::Channel::TextChannel { .. })
                            )
                        })
                        .map(|c| (sv.id.clone(), c.clone()))
                })
            };
            if let Some((server, channel)) = target {
                state.update(cx, |s, cx| {
                    s.navigate(Route::Channel { server, channel }, cx)
                });
            }
        }
        "msgx-gif" | "msgx-sticker" => {
            let Some(channel) = state.read(cx).current_channel() else {
                return;
            };
            let side = if cmd == "msgx-gif" {
                super::media_picker::Side::Gif
            } else {
                super::media_picker::Side::Sticker
            };
            let st = state.clone();
            if let Some(w) = cx.active_window().or_else(|| cx.windows().first().copied()) {
                let _ = w.update(cx, |_, window, cx| {
                    super::media_picker::toggle(&st, &channel, side, window, cx)
                });
            }
        }
        "msgx-rec" => {
            if let Some(channel) = state.read(cx).current_channel() {
                super::recorder::open(&channel, cx);
            }
        }
        "msgx-rec-send" => super::recorder::send(state, None, cx),
        // `msgx-channels <n>`: n more text channels in this server (local
        // stack only), so the channel list scrolls (UnreadCallout)
        "msgx-channels" => {
            let Some(server) = state.read(cx).current_server().map(str::to_owned) else {
                return;
            };
            let n: usize = rest.trim().parse().unwrap_or(12).min(30);
            for i in 1..=n {
                let server = server.clone();
                let body: v0::DataCreateServerChannel = match serde_json::from_value(
                    serde_json::json!({ "name": format!("msgx-{i}") }),
                ) {
                    Ok(b) => b,
                    Err(_) => return,
                };
                super::call(
                    state,
                    cx,
                    move |api| async move { api.create_channel(&server, &body).await },
                    |r, _| log::warn!("msgx-channels: {}", if r.is_ok() { "ok" } else { "failed" }),
                );
            }
        }
        // `msgx-goto <name>`, `msgx-sticker-post <file>`, `msgx-mention <user> [text]`, `msgx-callout-click`, `msgx-drop-channels`: the channel of that name in this server
        "msgx-goto" => {
            // `msgx-goto <name> [last|n]`: same-named channels in the order made
            let mut words = rest.split_whitespace();
            let name = words.next().unwrap_or_default();
            let pick = words.next().unwrap_or("0");
            let found = {
                let s = state.read(cx);
                let server = s.current_server().map(str::to_owned);
                server.and_then(|server| {
                    let mut ids: Vec<&str> = s
                        .store
                        .channels
                        .values()
                        .filter(|c| matches!(c, v0::Channel::TextChannel { name: n, server: sv, .. } if n == name && *sv == server))
                        .map(|c| c.id())
                        .collect();
                    ids.sort();
                    let ix = if pick == "last" { ids.len().saturating_sub(1) } else { pick.parse().unwrap_or(0) };
                    ids.get(ix).map(|id| (server.clone(), (*id).to_owned()))
                })
            };
            match found {
                Some((server, channel)) => state.update(cx, |s, cx| {
                    s.navigate(Route::Channel { server, channel }, cx)
                }),
                None => log::warn!("msgx-goto: no channel {name}"),
            }
        }
        // `msgx-sticker-post <path.gif|png>`: add the picture as a sticker of
        // this server (local stack) and send it here
        "msgx-sticker-post" => {
            let (server, channel, base) = {
                let s = state.read(cx);
                (
                    s.current_server().map(str::to_owned),
                    s.current_channel(),
                    s.config
                        .as_ref()
                        .and_then(|c| c.files_url())
                        .unwrap_or_default(),
                )
            };
            let (Some(server), Some(channel)) = (server, channel) else {
                return;
            };
            let path = std::path::PathBuf::from(rest.trim());
            let Ok(bytes) = std::fs::read(&path) else {
                log::warn!("msgx-sticker-post: cannot read the file");
                return;
            };
            let filename = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "sticker.gif".into());
            let mime = if filename.ends_with(".gif") {
                "image/gif"
            } else {
                "image/png"
            };
            super::call(
                state,
                cx,
                move |api| async move {
                    let id = api
                        .upload(&base, "stickers", &filename, &bytes, mime)
                        .await?;
                    let owner = zrzur_core::routes_core::StickerOwner::of_server(&server);
                    let sticker = api
                        .create_sticker::<serde_json::Value>(
                            &owner,
                            &id,
                            &serde_json::json!({ "name": "msgx_bounce" }),
                        )
                        .await?;
                    let sid = sticker
                        .get("_id")
                        .and_then(|v| v.as_str())
                        .unwrap_or(&id)
                        .to_owned();
                    api.send_sticker(&channel, &sid).await
                },
                |r, _| {
                    log::warn!(
                        "msgx-sticker-post: {}",
                        match &r {
                            Ok(_) => "ok".to_owned(),
                            Err(e) => e.clone(),
                        }
                    )
                },
            );
        }
        // `msgx-mention <username> [text]`: send "<@id> text" here (a real mention)
        "msgx-mention" => {
            let mut it = rest.trim().splitn(2, ' ');
            let name = it.next().unwrap_or_default().to_owned();
            let text = it.next().unwrap_or_default().to_owned();
            let s = state.read(cx);
            let (Some(user), Some(channel)) = (
                s.store
                    .users
                    .values()
                    .find(|u| u.username == name)
                    .map(|u| u.id.clone()),
                s.current_channel(),
            ) else {
                log::warn!("msgx-mention: no user {name}");
                return;
            };
            let content = format!("<@{user}> {text}");
            state.update(cx, |s, cx| s.send_message(&channel, &content, vec![], cx));
        }
        // `msgx-drop-channels`: delete this server's text channels named
        // `msgx-<number>` (the ones `msgx-channels` made), a few per second
        "msgx-drop-channels" => {
            let ids: Vec<String> = {
                let s = state.read(cx);
                let Some(server) = s.current_server().map(str::to_owned) else {
                    return;
                };
                s.store
                    .channels
                    .values()
                    .filter(|c| matches!(c, v0::Channel::TextChannel { name, server: sv, .. }
                        if *sv == server && name.strip_prefix("msgx-").is_some_and(|n| !n.is_empty() && n.chars().all(|ch| ch.is_ascii_digit()))))
                    .map(|c| c.id().to_owned())
                    .collect()
            };
            log::warn!("msgx-drop-channels: {} to delete", ids.len());
            let st = state.clone();
            cx.spawn(async move |cx| {
                for id in ids {
                    cx.update(|cx| {
                        super::call(
                            &st,
                            cx,
                            move |api| async move { api.delete_channel(&id, false).await },
                            |r, _| {
                                log::warn!(
                                    "msgx-drop-channels: {}",
                                    match &r {
                                        Ok(_) => "ok".to_owned(),
                                        Err(e) => e.clone(),
                                    }
                                )
                            },
                        )
                    });
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(700))
                        .await;
                }
            })
            .detach();
        }
        "msgx-callout-click" => {
            if let Some(server) = state.read(cx).current_server().map(str::to_owned) {
                super::unread_callout::dev_click(&server, cx)
            }
        }
        "msgx-play" => super::media::dev_play(rest.trim(), cx),
        "msgx-volume" => super::media::dev_volume(rest.trim().parse().ok(), cx),
        "msgx-close" => {
            super::media_picker::close(cx);
            super::recorder::close(cx);
        }
        "msgx-type" => {
            let Some(composer) = super::autocomplete::composer(cx) else {
                log::warn!("msgx-type: no message box yet");
                return;
            };
            let text = rest.to_owned();
            // the window that holds the message box
            let target = cx
                .windows()
                .into_iter()
                .find(|w| w.downcast::<gpui_component::Root>().is_some());
            if let Some(w) = cx.active_window().or(target) {
                let r = w.update(cx, |_, window, cx| {
                    composer.update(cx, |c, cx| {
                        c.set_value(text.clone(), window, cx);
                        c.focus(window, cx);
                        // the caret at the end, as after typing
                        let end = text.len();
                        c.set_selected_range(end..end, cx);
                    });
                    let channel = state.read(cx).current_channel();
                    super::composer_emoji::sync(&composer, state, channel.as_deref(), cx);
                });
                log::warn!(
                    "msgx-type: {}",
                    if r.is_ok() { "set" } else { "window gone" }
                );
            }
        }
        // `msgx-block <username>`, `msgx-unblock <username>`, `msgx-ignore <username>` (toggles)
        "msgx-block" | "msgx-unblock" | "msgx-ignore" => {
            let name = rest.trim().to_owned();
            let Some(user) = state
                .read(cx)
                .store
                .users
                .values()
                .find(|u| u.username == name || u.id == name)
                .map(|u| u.id.clone())
            else {
                log::warn!("{cmd}: no user {name}");
                return;
            };
            match cmd {
                "msgx-ignore" => crate::ui::menus::prefs::toggle_ignore(state, &user, cx),
                "msgx-block" => super::call(
                    state,
                    cx,
                    move |api| async move { api.block(&user).await },
                    |r, _| log::warn!("msgx-block: {}", if r.is_ok() { "ok" } else { "failed" }),
                ),
                _ => super::call(
                    state,
                    cx,
                    move |api| async move { api.unblock(&user).await },
                    |r, _| log::warn!("msgx-unblock: {}", if r.is_ok() { "ok" } else { "failed" }),
                ),
            }
        }
        _ => {}
    }
    cx.refresh_windows();
}

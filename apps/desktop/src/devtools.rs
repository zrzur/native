//! Development builds only: drive the app from a file so the local
//! end-to-end checks can run without anyone at the keyboard.
//!
//! The file named by `ZRZUR_DEV_COMMANDS` is read every 300 ms; each new
//! line is one command, then the file is emptied. Commands:
//!
//! - `friends` · `pending` (friends tab) · `dm <channel>` · `server <id>`
//! - `channel <server> <channel>` · `send <text>` · `settings [page]`
//! - `close` (close a modal or settings) · `lang <code>` · `quit`
//!
//! Nothing of this exists in release builds (`#[cfg(debug_assertions)]`
//! at the module import).

use std::path::PathBuf;
use std::time::Duration;

use gpui::{App, AppContext, AsyncApp, Entity};

use crate::state::{AppState, DevCommand, Route};

pub fn start(state: Entity<AppState>, cx: &mut App) {
    let Ok(path) = std::env::var("ZRZUR_DEV_COMMANDS") else { return };
    let path = PathBuf::from(path);
    log::warn!("dev commands enabled from {}", path.display());
    cx.spawn(async move |cx: &mut AsyncApp| {
        loop {
            cx.background_executor().timer(Duration::from_millis(300)).await;
            let Ok(text) = std::fs::read_to_string(&path) else { continue };
            if text.trim().is_empty() {
                continue;
            }
            let _ = std::fs::write(&path, "");
            for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
                let (cmd, rest) = line.split_once(' ').unwrap_or((line, ""));
                let rest = rest.trim().to_owned();
                if cmd == "quit" {
                    let _ = cx.update(|cx| cx.quit());
                    return;
                }
                let _ = state.update(cx, |s, cx| match cmd {
                    "friends" => s.navigate(Route::Friends, cx),
                    "dm" => s.navigate(Route::Conversation(rest), cx),
                    "server" => s.open_server(&rest, cx),
                    "channel" => {
                        let mut it = rest.split_whitespace();
                        if let (Some(server), Some(channel)) = (it.next(), it.next()) {
                            s.navigate(Route::Channel { server: server.into(), channel: channel.into() }, cx);
                        }
                    }
                    "send" => {
                        if let Some(c) = s.current_channel() {
                            s.send_message(&c, &rest, vec![], cx);
                        }
                    }
                    other => s.dev(DevCommand { name: other.to_owned(), arg: rest }, cx),
                });
            }
        }
    })
    .detach();
}

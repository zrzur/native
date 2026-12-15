//! Development builds only (lane "features"): API calls with the app's own
//! session, to seed and check polls, events, tournaments and billing on the
//! local stack without handling any token by hand.
//!
//! `feat-api <METHOD> <path> [json body]` — the answer (status and up to
//! 4000 characters of body) is appended to `feat-out.txt` beside the dev
//! command file. Only local API bases are allowed; the session token is
//! never written anywhere.

use std::io::Write as _;
use std::path::PathBuf;

use gpui::{App, AsyncApp, Entity};

use crate::state::AppState;

fn out_path() -> Option<PathBuf> {
    let cmd = std::env::var("ZRZUR_DEV_COMMANDS").ok()?;
    Some(PathBuf::from(cmd).parent()?.join("feat-out.txt"))
}

fn write_out(line: &str) {
    let Some(path) = out_path() else { return };
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(f, "{line}");
    }
}

fn is_local(base: &str) -> bool {
    let rest = base.trim_start_matches("http://").trim_start_matches("https://");
    rest.starts_with("127.0.0.1") || rest.starts_with("localhost") || rest.starts_with("[::1]")
}

pub fn dev(state: &Entity<AppState>, cmd: &str, rest: &str, cx: &mut App) {
    // `feat-vote <channel> <message|last> <answer>`: press a poll answer
    if cmd == "feat-vote" {
        let w: Vec<&str> = rest.split_whitespace().collect();
        if let [channel, message, answer] = w[..]
            && let Ok(answer) = answer.parse::<u32>()
        {
            crate::ui::poll::dev_press(state, channel, message, answer, cx);
        }
        return;
    }
    // `feat-redeem <code>`: press "Redeem" on a gift
    if cmd == "feat-redeem" {
        crate::ui::gift_card::dev_redeem(state, rest.trim(), cx);
        return;
    }
    if cmd != "feat-api" {
        return;
    }
    let mut parts = rest.splitn(3, ' ');
    let (Some(method), Some(path)) = (parts.next(), parts.next()) else { return };
    let body = parts.next().map(str::trim).filter(|b| !b.is_empty());
    let Ok(method) = reqwest::Method::from_bytes(method.to_ascii_uppercase().as_bytes()) else { return };
    let body = match body.map(serde_json::from_str::<serde_json::Value>) {
        Some(Ok(v)) => Some(v),
        Some(Err(e)) => {
            write_out(&format!("{method} {path} -> bad json: {e}"));
            return;
        }
        None => None,
    };
    let Some(api) = state.read(cx).api.clone() else {
        write_out("no session");
        return;
    };
    if !is_local(api.base()) {
        write_out("refused: API base is not local");
        return;
    }
    // answers of these carry session tokens: never written to the out file
    if path.starts_with("/auth/") || path.starts_with("/bots") {
        write_out("refused: auth and bot routes are not allowed here");
        return;
    }
    let path = path.to_owned();
    cx.spawn(async move |_cx: &mut AsyncApp| {
        let label = format!("{method} {path}");
        let res = crate::runtime::run(async move {
            api.send_raw(method, &path, body, &zrzur_core::api::Extra::default()).await
        })
        .await;
        let line = match res {
            Ok(Ok(bytes)) => {
                let text: String = String::from_utf8_lossy(&bytes).chars().take(4000).collect();
                format!("{label} -> OK {text}")
            }
            Ok(Err(e)) => format!("{label} -> ERR {e:?}"),
            Err(e) => format!("{label} -> FAIL {e}"),
        };
        write_out(&line);
    })
    .detach();
}

//! `zrzur://` links (the Tauri app's `deep_link.rs`): `zrzur://invite/<code>`
//! opens the invite, `zrzur://server/<id>` and
//! `zrzur://channel/<server>/<channel>` open that place, and the e-mail
//! links of signing in (`zrzur://login/verify/<token>`,
//! `zrzur://login/reset/<token>`, …) open their page. Anything else is
//! ignored; every part must be a short plain id (letters, digits, `-`, `_`).
//! The installer registers the scheme; a link reaches the app as a start
//! argument, or through the single-instance pipe when Zrzur already runs.

use futures::StreamExt as _;
use gpui::{AnyWindowHandle, App, AsyncApp, Entity};

use crate::state::{AppState, Phase, Route};

pub use zrzur_core::links::{AuthLink, Link, parse};

/// The link this process was started with, if any
/// (secfix) `--url <link>` (the registered form) or a bare `zrzur://`
/// argument (older registrations); see `zrzur_core::links::command_line`.
pub fn from_args() -> Option<String> {
    crate::command_line().link.filter(|a| parse(a).is_some())
}

/// (lane xplat) Links the system hands over itself (macOS sends `zrzur://`
/// as an Apple Event, not as a start argument): main.rs passes
/// `Application::on_open_urls` here; kept until [`start`] takes them.
type Pending = (
    Vec<String>,
    Option<futures::channel::mpsc::UnboundedSender<String>>,
);
static SYSTEM: std::sync::Mutex<Pending> = std::sync::Mutex::new((Vec::new(), None));

pub fn from_system(urls: Vec<String>) {
    let mut s = SYSTEM.lock().unwrap_or_else(|e| e.into_inner());
    for url in urls.into_iter().filter(|u| parse(u).is_some()) {
        let message = format!("open {url}");
        match &s.1 {
            Some(tx) => drop(tx.unbounded_send(message)),
            None => s.0.push(message),
        }
    }
}

fn open(link: &Link, state: &Entity<AppState>, window: AnyWindowHandle, cx: &mut App) {
    match link.clone() {
        Link::Invite(code) => {
            let state = state.clone();
            let _ = window.update(cx, move |_, window, cx| {
                crate::ui::modals::server::invite_preview(window, cx, &state, &code)
            });
        }
        Link::Server(id) => state.update(cx, |s, cx| s.open_server(&id, cx)),
        Link::Channel { server, channel } => state.update(cx, |s, cx| {
            s.navigate(Route::Channel { server, channel }, cx)
        }),
        Link::ConnectionReturn { service, query } => {
            crate::ui::pages::service_return::open(state, service, query, cx)
        }
        // (lane dmove) Discord's answer for "Move from Discord"
        Link::DiscordMoveReturn { bot, query } => {
            let state = state.clone();
            let _ = window.update(cx, move |_, window, cx| {
                crate::ui::discord_move::on_return(&state, bot, query, window, cx)
            });
        }
        Link::Tournament(id) => {
            state.update(cx, |s, cx| s.navigate(Route::PublicTournament { id }, cx))
        }
        // (lane gaps) `/voice-sign-in`
        Link::VoiceSignIn(code) => {
            let state = state.clone();
            let _ = window.update(cx, move |_, window, cx| {
                crate::ui::modals::voice_sign_in::open(window, cx, &state, code);
            });
        }
        // (G-196) an e-mail link of signing in
        Link::Auth(link) => open_auth(&link, state, cx),
    }
}

/// (G-196) Signed out: the link's page on the sign-in screen (verify the
/// e-mail, choose a new password, …; `ui::auth::open_link`). Signed in the
/// app shows no sign-in pages: the page opens on the web app, where the
/// e-mail's link leads too.
fn open_auth(link: &AuthLink, state: &Entity<AppState>, cx: &mut App) {
    let path = link.path();
    if state.read(cx).phase == Phase::SignedOut {
        crate::ui::login::auth::open_link(&path, cx);
    } else {
        let s = state.read(cx);
        if let Some(page) = crate::ui::own_links::server_page(&s.api_base, s.config.as_ref(), &path)
        {
            cx.open_url(&page);
        }
    }
}

/// When a start link can open: once the account is loaded, or (a sign-in
/// page) once the app knows it is signed out.
fn can_open(link: &Link, state: &AppState) -> bool {
    state.store.me.is_some() || (matches!(link, Link::Auth(_)) && state.phase == Phase::SignedOut)
}

fn bring_forward(window: AnyWindowHandle, cx: &mut App) {
    cx.activate(true);
    // closed to the tray the window is hidden: activate_window alone does not
    // show it again (installtest 2026-12-15); the tray's Win32 show does both
    crate::desktop::tray::show(window, cx);
}

pub fn start(state: Entity<AppState>, window: AnyWindowHandle, cx: &mut App) {
    // a start link waits until the account is loaded (a sign-in page:
    // until the app knows it is signed out)
    if let Some(link) = from_args().and_then(|l| parse(&l)) {
        let state = state.clone();
        cx.spawn(async move |cx: &mut AsyncApp| {
            for _ in 0..60 {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(500))
                    .await;
                let ready = cx.update(|cx| can_open(&link, state.read(cx)));
                if ready {
                    cx.update(|cx| open(&link, &state, window, cx));
                    return;
                }
            }
        })
        .detach();
    }
    let (tx, system) = futures::channel::mpsc::unbounded::<String>();
    {
        let mut s = SYSTEM.lock().unwrap_or_else(|e| e.into_inner());
        for m in s.0.drain(..) {
            let _ = tx.unbounded_send(m);
        }
        s.1 = Some(tx);
    }
    let mut rx = match super::instance::listen() {
        Some(later_starts) => futures::stream::select(later_starts, system).boxed_local(),
        None => system.boxed_local(),
    };
    cx.spawn(async move |cx: &mut AsyncApp| {
        while let Some(message) = rx.next().await {
            let link = message.strip_prefix("open").map(str::trim).and_then(parse);
            cx.update(|cx| {
                bring_forward(window, cx);
                if let Some(link) = &link {
                    open(link, &state, window, cx);
                }
            });
        }
    })
    .detach();
}

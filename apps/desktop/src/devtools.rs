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

use gpui::{App, AsyncApp, Entity};

use crate::state::{AppState, DevCommand, Route};

// (lane coresdk) `dev-bot-token`, `dev-delete`: test bots for the core examples
mod bot_token;

pub fn start(state: Entity<AppState>, cx: &mut App) {
    let Ok(path) = std::env::var("ZRZUR_DEV_COMMANDS") else {
        return;
    };
    let path = PathBuf::from(path);
    log::warn!("dev commands enabled from {}", path.display());
    cx.spawn(async move |cx: &mut AsyncApp| {
        loop {
            cx.background_executor()
                .timer(Duration::from_millis(300))
                .await;
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            if text.trim().is_empty() {
                continue;
            }
            let _ = std::fs::write(&path, "");
            for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
                let (cmd, rest) = line.split_once(' ').unwrap_or((line, ""));
                let rest = rest.trim().to_owned();
                // (perf) when the command came, for `ZRZUR_PERF_FRAMES`
                gpui::perf_log::line(|| format!("cmd {line}"));
                // lane panels (ui/panels): `panel-pins`, `panel-threads`,
                // `panel-search <q>`, `panel-thread <id>`, `panel-close`,
                // `panel-preview <what> [arg]`
                if cmd.starts_with("panel-") {
                    let _ = cx.update(|cx| crate::ui::panels::dev(&state, cmd, &rest, cx));
                    continue;
                }
                // lane overlay (overlay/mod.rs): `overlay on|off|open|close|toggle|
                // preview|toast <text>|corner <n>|pin <widget>|always on|off|state`
                // (lane controls) `select-open <element id>`: opens that select
                // (fixH) `skeleton-hold on|off`: the history's loading
                // placeholders stay up (screenshots of the loading state)
                // (G-194, G-195) `signin-step logging-in|onboarding|age|age-confirm|
                // refused|failed|off`: the sign-in page shows that step, made up
                // here (no request; signed out only, the steps are its pages)
                if cmd == "signin-step" {
                    use crate::signin::Step;
                    let step = match rest.as_str() {
                        "logging-in" => Some(Step::LoggingIn),
                        "onboarding" => Some(Step::Onboarding),
                        "age" | "age-confirm" => Some(Step::AgeRequired),
                        "refused" => Some(Step::Refused),
                        "failed" => Some(Step::Failed),
                        _ => None,
                    };
                    if rest == "age-confirm" {
                        let now = chrono::Local::now();
                        use chrono::Datelike as _;
                        if let Ok(mut p) = crate::ui::login::auth::steps::PREVIEW_CONFIRM.lock() {
                            *p = Some(format!("{:04}-{:02}", now.year() - 10, now.month()));
                        }
                    }
                    let _ = cx.update(|cx| {
                        state.update(cx, |s, cx| {
                            s.signin.preview(step);
                            cx.notify();
                        })
                    });
                    continue;
                }
                if cmd == "skeleton-hold" {
                    crate::ui::kit::skeleton::hold(rest != "off");
                    let _ = cx.update(|cx| cx.refresh_windows());
                    continue;
                }
                if cmd == "select-open" {
                    crate::ui::kit::select::dev_open(&rest);
                    let _ = cx.update(|cx| cx.refresh_windows());
                    continue;
                }
                // `toast-test [channel]`: a message toast for that conversation
                // (the open one when none is given)
                #[cfg(windows)]
                if cmd == "toast-test" {
                    let channel = if rest.is_empty() {
                        cx.update(|cx| state.read(cx).current_channel())
                            .unwrap_or_default()
                    } else {
                        rest
                    };
                    log::warn!("dev toast-test: {channel}");
                    crate::parity::toast::show_test(&channel);
                    continue;
                }
                // (fixU) `call-toast-test [channel]`: an incoming call's toast
                // (Decline / Accept) for that conversation; nothing rings, so
                // its buttons do nothing
                #[cfg(windows)]
                if cmd == "call-toast-test" {
                    let channel = if rest.is_empty() {
                        cx.update(|cx| state.read(cx).current_channel())
                            .unwrap_or_default()
                    } else {
                        rest
                    };
                    let title = cx
                        .update(|cx| state.read(cx).store.me().map(|u| u.username.clone()))
                        .unwrap_or_default();
                    crate::parity::toast::show_call(
                        &channel,
                        title,
                        zrzur_i18n::t("is calling you").into_owned(),
                        None,
                    );
                    continue;
                }
                if cmd == "overlay" {
                    let _ = cx.update(|cx| crate::overlay::dev(&rest, cx));
                    continue;
                }
                // (G-042) `reminder-due <channel> <message>`: a reminder coming
                // due for that message, made up here (nothing goes to the
                // server); a message id that is not loaded shows the gone line
                if cmd == "reminder-due" {
                    let mut words = rest.split_whitespace();
                    let (channel, message) = (
                        words.next().unwrap_or_default().to_owned(),
                        words.next().unwrap_or_default().to_owned(),
                    );
                    let event = serde_json::json!({
                        "type": "MessageReminderDue",
                        "reminder": {
                            "_id": "dev-reminder", "message": message, "channel": channel,
                            "due_at": 0, "created_at": 0, "available": true
                        }
                    });
                    if let Ok(e) = serde_json::from_value::<zrzur_core::types::EventV1>(event) {
                        let _ = cx.update(|cx| {
                            crate::ui::messages::reminders::on_gateway(&e, &state, cx)
                        });
                    }
                    continue;
                }
                // (lane polish3) `link-open <url> <shown text>`: as a click on a
                // message link (the link warning for a look-alike link)
                if cmd == "link-open" {
                    let (url, shown) = rest
                        .split_once(' ')
                        .unwrap_or((rest.as_str(), rest.as_str()));
                    let (url, shown) = (url.to_owned(), shown.to_owned());
                    let _ = cx.update(|cx| {
                        if let Some(w) =
                            cx.active_window().or_else(|| cx.windows().first().copied())
                        {
                            let _ = w.update(cx, |_, window, cx| {
                                crate::ui::link_open::open_user_link(&url, &shown, window, cx)
                            });
                        }
                    });
                    continue;
                }
                // a bot's form with every field kind: `bot-form [channel]`
                if cmd == "bot-form" {
                    let _ = cx.update(|cx| {
                        crate::ui::interactions::modal::dev_form(&state, rest.trim(), cx)
                    });
                    continue;
                }
                // the design kit (ui/kit): `kit [section]`, `kit-theme <preset>`,
                // `kit-motion on|off|reduced`
                // (lane fixJ) button motion: `alive-preview` (the call buttons
                // of a made-up call, nothing joined), `alive-hover <id part>`,
                // `alive-press <id part>`, `alive-off`
                // the picture viewer in a window of its own, on the own avatar:
                // `viewer-test`, `viewer-test-cmd <factor> [x y]|fit`
                #[cfg(debug_assertions)]
                if cmd == "clip-test" || cmd == "clip-test-state" {
                    let _ = cx.update(|cx| {
                        if cmd == "clip-test" {
                            let src = rest.clone();
                            open_preview(
                                move |_: &mut gpui::Context<ClipPreview>| ClipPreview { src },
                                cx,
                            )
                        } else {
                            crate::ui::messages::media::dev_state(cx)
                        }
                    });
                    continue;
                }
                #[cfg(debug_assertions)]
                if cmd == "viewer-test" || cmd == "viewer-test-cmd" {
                    let _ = cx.update(|cx| {
                        if cmd == "viewer-test" {
                            viewer_preview(&state, cx)
                        } else if let Some(w) = cx.windows().last().copied() {
                            let _ = w.update(cx, |_, window, _| {
                                crate::ui::image_viewer::dev(&rest, window)
                            });
                        }
                    });
                    continue;
                }
                if cmd.starts_with("alive-") {
                    let _ = cx.update(|cx| match cmd {
                        "alive-preview" => alive_preview(state.clone(), cx),
                        _ => crate::ui::kit::alive::dev(cmd, &rest, cx),
                    });
                    continue;
                }
                if cmd == "kit" || cmd.starts_with("kit-") {
                    let _ = cx.update(|cx| crate::ui::kit::gallery::dev(cmd, &rest, cx));
                    continue;
                }
                // voice calls (voice.rs): `voice-join <channel>`, `voice-leave`,
                // `voice-mute`, `voice-deafen`
                if cmd.starts_with("voice-") {
                    let _ = cx.update(|cx| match cmd {
                        "voice-join" => crate::voice::join(&state, &rest, cx),
                        "voice-leave" => crate::voice::leave(cx),
                        "voice-mute" => crate::voice::toggle_mute(&state, cx),
                        "voice-deafen" => crate::voice::toggle_deafen(&state, cx),
                        // drawn as speaking, without a microphone: `voice-speak <user id> on|off`
                        "voice-speak" => crate::voice::dev_speak(&rest, cx),
                        "voice-preview" => voice_preview(state.clone(), rest.clone(), cx),
                        "voice-settings" => voice_settings_preview(state.clone(), cx),
                        // the call views (ui/voice): `voice-share` (picker),
                        // `voice-share-now` (main screen), `voice-unshare`,
                        // `voice-full`, `voice-focus <user> [screen]`,
                        // `voice-others`, `voice-sounds`, `voice-call <dm>`
                        "voice-share" => crate::ui::voice::screen::toggle(&state, cx),
                        // (fixK) the share picker with nothing behind its Start
                        // button; `dlg tab window|screen|devices`, `dlg settings`,
                        // `dlg mode custom`, `dlg hd on` drive it
                        "voice-picker-preview" => {
                            crate::ui::voice::screen::open_preview(&state, cx)
                        }
                        // (fixK) `voice-fake <channel> [people] [chat]`: the call view of
                        // a made-up call in a window of its own (nothing is joined);
                        // (fixL) `voice-fake <channel> [people] float`: the room's chat
                        // with the floating call card over it
                        "voice-fake" => voice_fake_preview(state.clone(), rest.clone(), cx),
                        // (lane perffix) `voice-share-now [w h fps]`: the first screen at that size
                        "voice-share-now" => crate::voice::start_share(
                            zrzur_voice::screen::Kind::Screen,
                            None,
                            {
                                let n: Vec<u32> = rest
                                    .split_whitespace()
                                    .filter_map(|x| x.parse().ok())
                                    .collect();
                                match n[..] {
                                    [width, height, fps] => {
                                        zrzur_voice::screen::Limit { width, height, fps }
                                    }
                                    _ => zrzur_voice::screen::Limit::BASIC,
                                }
                            },
                            zrzur_voice::screen::Content::Motion,
                            cx,
                        ),
                        "voice-unshare" => crate::voice::stop_share(cx),
                        // (lane callvideo) camera on/off (`ZRZUR_TEST_CAMERA=1`: a test picture)
                        "voice-camera" => crate::voice::toggle_camera(cx),
                        // (lane callvideo) as if the pointer moved over the call: the
                        // shared screen's buttons show (ui/screens/call_bar.rs)
                        "voice-touch" => crate::ui::screens::call_bar::touch(cx),
                        "voice-full" => crate::voice::toggle_fullscreen(cx),
                        // `voice-react <number of the person, 0 = you> <emoji>`: only drawn here
                        "voice-react" => {
                            let mut it = rest.split_whitespace();
                            let n: usize = it.next().and_then(|x| x.parse().ok()).unwrap_or(0);
                            let emoji = it.next().unwrap_or("👍").to_owned();
                            let seat = crate::voice::get(cx).and_then(|v| {
                                let v = v.read(cx);
                                let who = if n == 0 {
                                    v.me.clone()
                                } else {
                                    v.people.get(n - 1).map(|p| p.id.clone())
                                };
                                v.channel.clone().zip(who)
                            });
                            if let Some((channel, who)) = seat {
                                crate::ui::voice::reactions::show(&channel, &who, &emoji, cx);
                            }
                        }
                        // `voice-status <text>`: shown for every room with
                        // people in it, here only; nothing is sent
                        "voice-status" => {
                            let text = rest.clone();
                            state.update(cx, |s, cx| {
                                let rooms: Vec<String> = s
                                    .store
                                    .voice
                                    .iter()
                                    .filter(|(_, l)| !l.is_empty())
                                    .map(|(id, _)| id.clone())
                                    .collect();
                                for room in rooms {
                                    s.store.voice_status.insert(room, text.clone());
                                }
                                cx.notify();
                            });
                        }
                        "voice-others" => crate::voice::toggle_show_bar(cx),
                        "voice-focus" => {
                            let mut it = rest.split_whitespace();
                            let mut who = it.next().unwrap_or_default().to_owned();
                            // (lane voicex) `me`: your own tile
                            if who == "me" {
                                who = crate::voice::get(cx)
                                    .and_then(|v| v.read(cx).me.clone())
                                    .unwrap_or_default();
                            }
                            // `share`: the shared screen of the call
                            if who == "share" {
                                let id = crate::voice::get(cx).and_then(|v| {
                                    v.read(cx)
                                        .media
                                        .iter()
                                        .find(|(_, m)| m.screen)
                                        .map(|(id, _)| id.clone())
                                });
                                crate::voice::set_focus(
                                    id.map(|id| (id, zrzur_voice::VideoSource::Screen)),
                                    cx,
                                );
                                return;
                            }
                            let src = if it.next() == Some("screen") {
                                zrzur_voice::VideoSource::Screen
                            } else {
                                zrzur_voice::VideoSource::Camera
                            };
                            // (lane perffix) sets the focus (a screen that starts is
                            // already focused by itself, so a toggle took it away);
                            // `voice-focus off`: the grid again
                            crate::voice::set_focus(
                                (who != "off" && !who.is_empty()).then_some((who, src)),
                                cx,
                            )
                        }
                        // (lane perffix) `voice-screen-full <user>|off`: a shared screen alone (the tile's second click)
                        "voice-screen-full" => {
                            let who = rest.trim().to_owned();
                            crate::voice::toggle_screen_full(
                                (who != "off" && !who.is_empty())
                                    .then_some((who, zrzur_voice::VideoSource::Screen)),
                                cx,
                            )
                        }
                        "voice-sounds" => crate::ui::voice::soundboard::toggle(&state, cx),
                        "voice-call" => crate::voice::start_call(&state, &rest, cx),
                        "voice-go" => crate::voice::dev_go(&state, &rest, cx),
                        "voice-details" => crate::ui::voice::connection::toggle(&state, cx),
                        _ => {}
                    });
                    continue;
                }
                // (lane voicex) in-app tabs and Screen layout: `tabs on|off|open <path>|
                // activate <n>|close <n>|split [n]|unsplit|swap|focus side|main|back|forward|reopen`,
                // `screen-parts force [off]|chat|rooms|call|stream|split <n> [kind]|fold <n>|kind <n> <kind>|place <n> <path>|pick <n>`
                // (lane screens) `win-size <w> <h>`, `win-pos <x> <y>`, `win-info`,
                // `drawer menu|page`, `win-sidebar`, `win-members`, `win-window <path>`
                if cmd.starts_with("win-") || cmd == "drawer" {
                    let _ = cx.update(|cx| {
                        if cmd == "win-window" {
                            crate::ui::screens::windows::open_place(&state, rest.clone(), cx)
                        } else if cmd == "win-rooms" {
                            // the voice channels of every server, for call tests
                            let s = state.read(cx);
                            for id in s.store.channels.keys() {
                                if crate::ui::voice_channel::is_voice(s, id) {
                                    log::warn!(
                                        "dev win-rooms: {id} {}",
                                        crate::ui::tabs::label(s, &format!("/channel/{id}"), false)
                                            .name
                                    );
                                }
                            }
                        } else {
                            crate::ui::screens::dev(cmd, &rest, cx)
                        }
                    });
                    continue;
                }
                // (lane dnd) drag to reorder without a pointer (ui/dnd)
                if cmd.starts_with("dnd-") {
                    let _ = cx.update(|cx| crate::ui::dnd::dev(&state, cmd, &rest, cx));
                    continue;
                }
                if cmd == "dev-bot-token" || cmd == "dev-delete" {
                    let _ = cx.update(|cx| bot_token::run(&state, cmd, &rest, cx));
                    continue;
                }
                if cmd == "tabs" || cmd == "screen-parts" {
                    let _ = cx.update(|cx| match cmd {
                        "tabs" => crate::ui::tabs::dev(&rest, cx),
                        // `screen-parts gallery`, `screen-parts set <n>` (what part n shows)
                        _ if rest == "gallery" || rest == "shut" || rest.starts_with("set ") => {
                            crate::ui::screen_parts::gallery::dev(&state, &rest, cx)
                        }
                        _ => crate::ui::screen_parts::dev(&rest, cx),
                    });
                    continue;
                }
                // home lane (ui/home.rs, inbox.rs, discover.rs, teams.rs):
                // `home`, `discover`, `teams` go there; `inbox
                // mentions|saved|reminders` opens the box; `home-preview
                // home|discover|teams` opens the page in a window of its own
                // (until the shell routes to it)
                if matches!(
                    cmd,
                    "home"
                        | "discover"
                        | "teams"
                        | "inbox"
                        | "home-preview"
                        | "team"
                        | "team-wings"
                        | "team-manage"
                        | "team-edit"
                        | "team-new"
                ) {
                    let _ = cx.update(|cx| match cmd {
                        "inbox" => {
                            if let Some(w) =
                                cx.active_window().or_else(|| cx.windows().first().copied())
                            {
                                let _ = w.update(cx, |_, window, cx| {
                                    crate::ui::inbox::dev(cmd, &rest, window, cx, &state)
                                });
                            }
                        }
                        "home-preview" => home_preview(state.clone(), rest.clone(), cx),
                        _ => {
                            let _ = crate::ui::home::dev(cmd, &rest, &state, cx)
                                || crate::ui::discover::dev(cmd, &rest, &state, cx)
                                || crate::ui::teams::dev(cmd, &rest, &state, cx);
                        }
                    });
                    continue;
                }
                // context menus (ui/menus): `menu-server <id>`, `menu-channel <id>`,
                // `menu-user <id> [server] [channel]`, `menu-sub <row>`… (menus/dev.rs)
                if cmd.starts_with("menu-") {
                    let _ = cx.update(|cx| crate::ui::menus::dev::dev(&state, cmd, &rest, cx));
                    continue;
                }
                // the app's own player (media/): `media-test <url-or-path>`,
                // `media-test-cmd play|pause|seek <s>|mute|vol <v>`
                if cmd == "media-test" || cmd == "media-test-cmd" {
                    let _ = cx.update(|cx| {
                        if cmd == "media-test" {
                            crate::media::player::open_test(rest.clone(), cx)
                        } else {
                            crate::media::player::test_cmd(&rest, cx)
                        }
                    });
                    continue;
                }
                // lane features (features_dev.rs): `feat-api <METHOD> <path> [json]`
                if cmd.starts_with("feat-") {
                    let _ = cx.update(|cx| crate::features_dev::dev(&state, cmd, &rest, cx));
                    continue;
                }
                // lane msgx (ui/messages/dev.rs): `msgx-open`, `msgx-gif`,
                // `msgx-sticker`, `msgx-rec`, `msgx-close`, `msgx-type <text>`
                if cmd.starts_with("msgx-") {
                    let _ = cx.update(|cx| crate::ui::messages::dev::dev(&state, cmd, &rest, cx));
                    continue;
                }
                // lane setx (ui/settings/setx_dev.rs): `setx-age`, `setx-program <program> [target]`,
                // `setx-discovery`, `settings-scroll <px|bottom|top>`
                if cmd.starts_with("setx-") || cmd == "settings-scroll" {
                    let _ =
                        cx.update(|cx| crate::ui::settings::setx_dev::dev(&state, cmd, &rest, cx));
                    continue;
                }
                // lane select (ui/selection_dev.rs): `sel-drag`, `sel-click`, `sel-right`, `sel-copy`, `sel-spell`
                if cmd.starts_with("sel-") {
                    let _ = cx.update(|cx| crate::ui::selection_dev::dev(cmd, &rest, cx));
                    continue;
                }
                // lane listrules (ui/discover_listing.rs): `listrules-missing`,
                // `listrules-complete`, `listrules-off` (K34 checklist preview)
                if cmd.starts_with("listrules-") {
                    crate::ui::discover_listing::dev(cmd);
                    let _ = cx.update(|cx| cx.refresh_windows());
                    continue;
                }
                // (proposal 0052) `role-style-fake <server|here> <role|name|all> <json|none>` and
                // `role-style-off <server> on|off`: a role's name style or the
                // server's switch, set in this copy only (nothing is sent), to
                // look at names in chat and the member list
                if cmd == "role-style-fake" || cmd == "role-style-off" {
                    let mut parts = rest.splitn(3, ' ');
                    let (a, b, c) = (
                        parts.next().unwrap_or(""),
                        parts.next().unwrap_or(""),
                        parts.next().unwrap_or(""),
                    );
                    let (a, b, c) = (a.to_owned(), b.to_owned(), c.to_owned());
                    let off = cmd == "role-style-off";
                    let _ = cx.update(|cx| {
                        // `here`: the server on screen
                        let a = if a == "here" {
                            state
                                .read(cx)
                                .current_server()
                                .map(str::to_owned)
                                .unwrap_or_default()
                        } else {
                            a
                        };
                        if off {
                            zrzur_core::role_name_style::set_switched_off(&a, b == "on");
                        } else {
                            // `all`: every role; else a role id or a role name
                            let known = state
                                .read(cx)
                                .store
                                .servers
                                .get(&a)
                                .map(|s| {
                                    s.roles
                                        .iter()
                                        .map(|(id, r)| (id.clone(), r.name.clone()))
                                        .collect::<Vec<_>>()
                                })
                                .unwrap_or_default();
                            let roles: Vec<String> = if b == "all" {
                                known.into_iter().map(|(id, _)| id).collect()
                            } else {
                                let named: Vec<String> = known
                                    .into_iter()
                                    .filter(|(_, n)| n.eq_ignore_ascii_case(&b))
                                    .map(|(id, _)| id)
                                    .collect();
                                if named.is_empty() {
                                    vec![b.clone()]
                                } else {
                                    named
                                }
                            };
                            for role in roles {
                                zrzur_core::role_name_style::set_role_style(
                                    &a,
                                    &role,
                                    serde_json::from_str(&c).ok(),
                                );
                            }
                        }
                        cx.refresh_windows();
                    });
                    continue;
                }
                // (lane infra) `crash-native`: a minidump without crashing (platform/minidump.rs)
                if cmd == "crash-native" {
                    crate::platform::minidump::dev_simulate();
                    continue;
                }
                if cmd == "quit" {
                    let _ = cx.update(|cx| cx.quit());
                    return;
                }
                let _ = state.update(cx, |s, cx| match cmd {
                    "friends" => s.navigate(Route::Friends, cx),
                    // `go <place>`: any place by its path (`go /designs`)
                    "go" => {
                        // `/server/./lobby`: the server on screen
                        let path = match &s.route {
                            Route::Channel { server, .. } => {
                                rest.replace("/./", &format!("/{server}/"))
                            }
                            _ => rest.clone(),
                        };
                        s.navigate(crate::ui::tabs::path_route(&path), cx)
                    }
                    "dm" => s.navigate(Route::Conversation(rest), cx),
                    // `saved`: the Saved Notes conversation
                    "saved" => {
                        let found = s.store.channels.values().find_map(|c| match c {
                            zrzur_core::models::Channel::SavedMessages { id, .. } => {
                                Some(id.clone())
                            }
                            _ => None,
                        });
                        if let Some(id) = found {
                            s.navigate(Route::Conversation(id), cx);
                        }
                    }
                    // (lane rtlfix) `open-dm <name>`: a group by its name, or a DM by the
                    // other person's display name
                    "open-dm" => {
                        let want = rest.trim().to_lowercase();
                        let found = s.store.conversations().into_iter().find_map(|c| {
                            let (id, name) = match c {
                                zrzur_core::models::Channel::Group { id, name, .. } => {
                                    (id.clone(), name.clone())
                                }
                                zrzur_core::models::Channel::DirectMessage { id, .. } => (
                                    id.clone(),
                                    s.store
                                        .dm_partner(c)
                                        .map(|u| s.store.display_name(&u.id, None))
                                        .unwrap_or_default(),
                                ),
                                _ => return None,
                            };
                            (name.to_lowercase() == want).then_some(id)
                        });
                        if let Some(id) = found {
                            s.navigate(Route::Conversation(id), cx);
                        }
                    }
                    "server" => s.open_server(&rest, cx),
                    // `first-channel <server name>`: that server's first text channel
                    "first-channel" => {
                        let found = s
                            .store
                            .servers
                            .values()
                            .find(|v| v.name == rest.trim())
                            .map(|v| v.id.clone());
                        if let Some(server) = found
                            && let Some(channel) = crate::ui::sidebar::visible_channels(s, &server)
                                .into_iter()
                                .next()
                        {
                            s.navigate(Route::Channel { server, channel }, cx);
                        }
                    }
                    "channel" => {
                        let mut it = rest.split_whitespace();
                        if let (Some(server), Some(channel)) = (it.next(), it.next()) {
                            s.navigate(
                                Route::Channel {
                                    server: server.into(),
                                    channel: channel.into(),
                                },
                                cx,
                            );
                        }
                    }
                    "send" => {
                        if let Some(c) = s.current_channel() {
                            s.send_message(&c, &rest, vec![], cx);
                        }
                    }
                    other => s.dev(
                        DevCommand {
                            name: other.to_owned(),
                            arg: rest,
                        },
                        cx,
                    ),
                });
            }
        }
    })
    .detach();
}

/// (lane fixJ) The call's buttons (`VoiceCallCardActions`, every tone) in a
/// window of their own, to look at their motion with `alive-hover` /
/// `alive-press`: nothing is joined and a click does nothing.
struct AlivePreview;

impl gpui::Render for AlivePreview {
    fn render(
        &mut self,
        _window: &mut gpui::Window,
        _cx: &mut gpui::Context<Self>,
    ) -> impl gpui::IntoElement {
        use crate::ui::voice::room::{Tone, control};
        use gpui::{ParentElement as _, Styled as _};
        let none = |_: &mut App| {};
        crate::ui::kit::hrow()
            .size_full()
            .gap(gpui::px(8.))
            .justify_center()
            .bg(crate::ui::voice::tok::bg_frame())
            .child(control(
                "vc-mic",
                "call-mic",
                "Mute".into(),
                Tone::Neutral,
                false,
                none,
            ))
            .child(control(
                "vc-deafen",
                "call-headphones-off",
                "Undeafen".into(),
                Tone::Off,
                false,
                none,
            ))
            .child(control(
                "vc-camera",
                "call-camera-off",
                "Start camera".into(),
                Tone::Neutral,
                false,
                none,
            ))
            .child(control(
                "vc-share",
                "call-share",
                "Stop sharing".into(),
                Tone::On,
                false,
                none,
            ))
            .child(control(
                "vc-leave",
                "call-end",
                "Disconnect".into(),
                Tone::Danger,
                false,
                none,
            ))
    }
}

fn alive_preview(_state: Entity<AppState>, cx: &mut App) {
    open_preview(|_: &mut gpui::Context<AlivePreview>| AlivePreview, cx);
}

/// A window with the voice views (call view, the people under the channel,
/// the voice panel) until they are wired into the shell: `voice-preview
/// <channel>`.
struct VoicePreview {
    state: Entity<AppState>,
    channel: String,
}

impl gpui::Render for VoicePreview {
    fn render(
        &mut self,
        _window: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) -> impl gpui::IntoElement {
        use gpui::{ParentElement as _, Styled as _};
        let p = crate::ui::colors(cx);
        let side = gpui_component::v_flex()
            .w(gpui::px(crate::theme::sizes::SIDEBAR))
            .h_full()
            .bg(p.bg_sidebar)
            .child(gpui::div().flex_1().p_2().children(
                crate::ui::voice_channel::sidebar_participants(&self.state, &self.channel, cx),
            ))
            .children(crate::ui::voice_panel::render(&self.state, cx));
        gpui_component::h_flex() // ltr-ok: dev preview window
            .size_full()
            .text_color(p.fg_primary)
            .child(side)
            .child(
                gpui::div()
                    .flex_1()
                    .h_full()
                    .child(crate::ui::voice_channel::render(
                        &self.state,
                        &self.channel,
                        None,
                        _window,
                        cx,
                    )),
            )
    }
}

/// A video as a chat message shows it, over the chat's own surface:
/// `clip-test <path>` (what it does: `clip-test-state`, in the log)
#[cfg(debug_assertions)]
struct ClipPreview {
    src: String,
}

#[cfg(debug_assertions)]
impl gpui::Render for ClipPreview {
    fn render(
        &mut self,
        _window: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) -> impl gpui::IntoElement {
        use gpui::{ParentElement as _, Styled as _};
        let p = crate::ui::colors(cx);
        let original = Some((self.src.clone(), "holiday.mp4".to_owned()));
        gpui::div()
            .size_full()
            .bg(p.bg_chat)
            .p(gpui::px(40.))
            .child(crate::ui::messages::media::video_player_with(
                &self.src, 520., 292., original, &p, cx,
            ))
    }
}

/// The picture viewer over an empty page
#[cfg(debug_assertions)]
struct ViewerPreview {
    viewer: crate::ui::image_viewer::Viewer,
    focus: gpui::FocusHandle,
}

#[cfg(debug_assertions)]
impl gpui::Render for ViewerPreview {
    fn render(
        &mut self,
        window: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) -> impl gpui::IntoElement {
        use gpui::{ParentElement as _, Styled as _};
        let p = crate::ui::colors(cx);
        gpui::div()
            .size_full()
            .bg(p.bg_chat)
            .child(crate::ui::image_viewer::render(
                &self.viewer,
                &self.focus,
                &p,
                window,
                |window, _| window.remove_window(),
            ))
    }
}

#[cfg(debug_assertions)]
fn viewer_preview(state: &Entity<AppState>, cx: &mut App) {
    let s = state.read(cx);
    let Some(viewer) = s
        .store
        .me()
        .and_then(|u| u.avatar.as_ref())
        .and_then(|f| crate::ui::image_viewer::Viewer::file(s, f, None))
    else {
        return log::warn!("viewer-test: no avatar");
    };
    // the viewer holds the keys, as in the app
    let focus = cx.focus_handle();
    let held = focus.clone();
    open_preview(
        move |_: &mut gpui::Context<ViewerPreview>| ViewerPreview { viewer, focus },
        cx,
    );
    cx.spawn(async move |cx| {
        cx.background_executor()
            .timer(std::time::Duration::from_millis(600))
            .await;
        cx.update(|cx| {
            if let Some(w) = cx.windows().last().copied() {
                let _ = w.update(cx, |_, window, cx| held.focus(window, cx));
            }
        });
    })
    .detach();
}

fn open_preview<V: 'static + gpui::Render>(
    build: impl FnOnce(&mut gpui::Context<V>) -> V + 'static,
    cx: &mut App,
) {
    use gpui::AppContext as _;
    use gpui::prelude::*;
    let bounds = gpui::Bounds::centered(None, gpui::size(gpui::px(1000.), gpui::px(640.)), cx);
    let options = gpui::WindowOptions {
        window_bounds: Some(gpui::WindowBounds::Windowed(bounds)),
        ..Default::default()
    };
    cx.open_window(options, move |window, cx| {
        let view = cx.new(build);
        cx.new(|cx| gpui_component::Root::new(view, window, cx))
    })
    .detach_and_log_err(cx);
}

fn voice_preview(state: Entity<AppState>, channel: String, cx: &mut App) {
    let v = crate::voice::entity(cx);
    open_preview(
        move |cx: &mut gpui::Context<VoicePreview>| {
            cx.observe(&v, |_, _, cx| cx.notify()).detach();
            cx.observe(&state, |_, _, cx| cx.notify()).detach();
            VoicePreview { state, channel }
        },
        cx,
    );
}

/// (fixK) A made-up call in `channel` (you and the server's first members),
/// drawn as the voice channel page with the room's chat beside it, and the
/// channel's row with its call timer: nothing is joined or sent
/// The channel of the last pretend call (`voice-fake`), for its menus.
pub static FAKE_CALL: parking_lot::Mutex<String> = parking_lot::Mutex::new(String::new());

struct VoiceFake {
    state: Entity<AppState>,
    channel: String,
    call: crate::voice::VoiceState,
    chat: bool,
    /// (fixL) the floating call card over the chat instead of the call view
    float: bool,
    opened: std::time::Instant,
}

impl gpui::Render for VoiceFake {
    fn render(
        &mut self,
        window: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) -> impl gpui::IntoElement {
        use gpui::{IntoElement as _, ParentElement as _, Styled as _};
        let p = crate::ui::colors(cx);
        let name = match self.state.read(cx).store.channels.get(&self.channel) {
            Some(zrzur_core::models::Channel::TextChannel { name, .. }) => name.clone(),
            _ => String::new(),
        };
        let tok = crate::ui::voice::tok::fg_muted();
        let row = crate::ui::kit::hrow()
            .mx(gpui::px(8.))
            .mt(gpui::px(8.))
            .h(gpui::px(34.))
            .px(gpui::px(8.))
            .gap(gpui::px(8.))
            .rounded(gpui::px(8.))
            .bg(crate::ui::voice::tok::nav_selected())
            .child(crate::ui::voice::icon(
                "speaker-high",
                20.,
                crate::ui::voice::tok::presence_online(),
            ))
            .child(
                gpui::div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(gpui::px(15.))
                    .child(name.clone()),
            )
            .child(crate::ui::voice::preview::timer_text(
                self.opened.elapsed().as_millis() as u64 + 18_000,
            ));
        let side = gpui_component::v_flex()
            .w(gpui::px(crate::theme::sizes::SIDEBAR))
            .h_full()
            .bg(p.bg_sidebar)
            .text_color(tok)
            .child(row);
        let chat = self.chat.then(|| {
            gpui_component::v_flex()
                .size_full()
                .justify_end()
                .p(gpui::px(16.))
                .gap(gpui::px(6.))
                .child(
                    gpui::div()
                        .text_size(gpui::px(24.))
                        .font_weight(gpui::FontWeight::BOLD)
                        .text_color(p.fg_primary)
                        .child(name.clone()),
                )
                .child(
                    gpui::div()
                        .text_size(gpui::px(14.))
                        .text_color(tok)
                        .child("(the room's chat)"),
                )
                .into_any_element()
        });
        let page = if self.float {
            gpui::div()
                .relative()
                .size_full()
                .children(chat)
                .child(crate::ui::voice::float::area_probe())
                .child(crate::ui::voice::float::card(
                    &self.state,
                    &self.call,
                    window,
                    cx,
                ))
                // its menus (sizes, More) open here too
                .child(crate::ui::menus::overlay(cx))
                .into_any_element()
        } else {
            let call = crate::ui::voice_channel::render_with(
                &self.state,
                &self.channel,
                chat,
                Some(&self.call),
                window,
                cx,
            );
            gpui::div()
                .relative()
                .size_full()
                .child(call)
                .child(crate::ui::menus::overlay(cx))
                .into_any_element()
        };
        let page = gpui::div().flex_1().min_w_0().h_full().child(page);
        let row = gpui_component::h_flex() // ltr-ok: dev preview window, mirrored by hand
            .size_full()
            .bg(crate::ui::voice::tok::bg_frame())
            .text_color(p.fg_primary)
            .font_family(crate::ui::reading::ui_font());
        if crate::ui::is_rtl() {
            row.child(page).child(side)
        } else {
            row.child(side).child(page)
        }
    }
}

fn voice_fake_preview(state: Entity<AppState>, rest: String, cx: &mut App) {
    use gpui::AppContext as _;
    use gpui::prelude::*;
    let mut words = rest.split_whitespace();
    let mut channel = words.next().unwrap_or_default().to_owned();
    // (fixL) `auto`: a voice channel you may invite people to
    if channel == "auto" {
        let s = state.read(cx);
        let mut ids: Vec<&String> = s
            .store
            .channels
            .keys()
            .filter(|c| {
                crate::ui::voice_channel::is_voice(s, c)
                    && zrzur_core::permissions::can(
                        &s.store,
                        c,
                        zrzur_core::permissions::Permission::InviteOthers,
                    )
            })
            .collect();
        ids.sort();
        // the server whose members are loaded first: the call has people then
        let known = |c: &String| match s.store.channels.get(c) {
            Some(zrzur_core::models::Channel::TextChannel { server, .. }) => s
                .store
                .members
                .keys()
                .filter(|(sv, _)| sv == server)
                .count(),
            _ => 0,
        };
        ids.sort_by_key(|c| std::cmp::Reverse(known(c)));
        channel = ids.first().map(|c| c.to_string()).unwrap_or_default();
        log::info!("voice-fake: channel {channel}");
    }
    *FAKE_CALL.lock() = channel.clone();
    let count: usize = words
        .next()
        .and_then(|n| n.parse().ok())
        .unwrap_or(1)
        .clamp(1, 200);
    let third = words.next();
    let chat = third != Some("nochat");
    let float = third == Some("float");
    let (me, others) = {
        let s = state.read(cx);
        let me = s.store.me().map(|u| u.id.clone()).unwrap_or_default();
        let server = match s.store.channels.get(&channel) {
            Some(zrzur_core::models::Channel::TextChannel { server, .. }) => server.clone(),
            _ => String::new(),
        };
        let mut ids: Vec<String> = s
            .store
            .members
            .keys()
            .filter(|(sv, u)| *sv == server && *u != me)
            .map(|(_, u)| u.clone())
            .collect();
        ids.sort();
        // a full room: the same people again when the server has fewer (an
        // unknown id draws as a person not loaded yet)
        let real = ids.len();
        for n in real..count - 1 {
            ids.push(format!(
                "{}-{n}",
                ids.get(n % real.max(1))
                    .map(String::as_str)
                    .unwrap_or("person")
            ));
        }
        ids.truncate(count - 1);
        (me, ids)
    };
    let speaking = others.first().cloned();
    let mut call = crate::voice::VoiceState::dev_fake(&channel, &me, &others, speaking.as_deref());
    // (fixU) `voice-fake <channel> <n> <chat|nochat|float> reconnecting|disconnected|refused`:
    // the call after its connection dropped (getting back in, given up with
    // Rejoin and a translated error, or refused without Rejoin)
    match words.next() {
        Some("reconnecting") => call.session.phase = crate::voice::Phase::Reconnecting,
        Some("disconnected") => {
            call.session.phase = crate::voice::Phase::Disconnected;
            call.session.error = Some("CannotJoinCall (403)".into());
        }
        Some("refused") => {
            call.session.phase = crate::voice::Phase::Disconnected;
            call.session.can_rejoin = false;
            call.session.error = Some("VoiceRejoinRefused".into());
        }
        _ => {}
    }
    let bounds = gpui::Bounds::centered(None, gpui::size(gpui::px(1440.), gpui::px(860.)), cx);
    let options = gpui::WindowOptions {
        window_bounds: Some(gpui::WindowBounds::Windowed(bounds)),
        ..Default::default()
    };
    cx.open_window(options, move |window, cx| {
        let view = cx.new(|_| VoiceFake {
            state,
            channel,
            call,
            chat,
            float,
            opened: std::time::Instant::now(),
        });
        cx.new(|cx| gpui_component::Root::new(view, window, cx))
    })
    .detach_and_log_err(cx);
}

fn voice_settings_preview(state: Entity<AppState>, cx: &mut App) {
    struct Page(Entity<crate::ui::voice_settings::VoiceSettingsPage>);
    impl gpui::Render for Page {
        fn render(
            &mut self,
            _w: &mut gpui::Window,
            cx: &mut gpui::Context<Self>,
        ) -> impl gpui::IntoElement {
            use gpui::{ParentElement as _, Styled as _};
            let p = crate::ui::colors(cx);
            gpui::div()
                .size_full()
                .p_8()
                .bg(p.bg_chat)
                .text_color(p.fg_primary)
                .child(self.0.clone())
        }
    }
    open_preview(
        move |cx: &mut gpui::Context<Page>| {
            use gpui::AppContext as _;
            Page(cx.new(|cx| crate::ui::voice_settings::VoiceSettingsPage::new(state, cx)))
        },
        cx,
    );
}

/// `home-preview home|discover|teams`: the home lane's page in a window the
/// size of the main area (948 x 770), until the shell routes to it.
fn home_preview(state: Entity<AppState>, page: String, cx: &mut App) {
    use gpui::AppContext as _;
    let bounds = gpui::Bounds::centered(None, gpui::size(gpui::px(948.), gpui::px(770.)), cx);
    let options = gpui::WindowOptions {
        window_bounds: Some(gpui::WindowBounds::Windowed(bounds)),
        ..Default::default()
    };
    let _ = cx.open_window(options, move |window, cx| {
        let view: gpui::AnyView = match page.as_str() {
            "discover" => cx
                .new(|cx| crate::ui::discover::DiscoverView::new(state.clone(), window, cx))
                .into(),
            "teams" => cx
                .new(|cx| crate::ui::teams::TeamsView::new(state.clone(), window, cx))
                .into(),
            _ => cx
                .new(|cx| crate::ui::home::HomeView::new(state.clone(), window, cx))
                .into(),
        };
        cx.new(|cx| gpui_component::Root::new(view, window, cx))
    });
}

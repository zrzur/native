//! Dialogs (the web's `components/modal/modals`): adding and joining a
//! server, invites, leaving, and creating, editing or deleting channels and
//! groups. Each dialog is a small view drawn inside gpui-component's
//! `Dialog`; it runs its own API call and closes itself.

pub mod channel;
pub mod kit;
pub mod server;
pub mod server_flow;
pub mod server_import;
// lane dlgmsg
pub mod bots;
pub mod community;
pub mod event_parts;
pub mod events;
pub mod events_window;
pub mod frame;
pub mod message;
pub mod misc;
pub mod moderation;
pub mod poll;
pub mod schedule;
// lane dlgsrv
pub mod account;
pub mod manage;
pub mod promote;
pub mod server_manage;
pub mod switcher;
pub mod thread_follow;
pub mod voice_dialogs;
// lane plus
pub mod plus;
pub mod plus_wings;
// lane chatfx
pub mod crop;
// lane routes
pub mod profile_roles;
// (lane gaps) `/voice-sign-in`
pub mod voice_sign_in;

/// (lane dlgsrv) `modal <name> [args…]` for this lane's dialogs that
/// `shell.rs` does not name itself; each file answers for its own.
#[cfg(debug_assertions)]
pub fn dev_open(
    name: &str,
    args: &[&str],
    window: &mut Window,
    cx: &mut App,
    state: &Entity<crate::state::AppState>,
) -> bool {
    server::dev_open(name, args, window, cx, state)
        || channel::dev_open(name, args, window, cx, state)
        || manage::dev_open(name, args, window, cx, state)
        || account::dev_open(name, args, window, cx, state)
        || switcher::dev_open(name, args, window, cx, state)
        || promote::dev_open(name, args, window, cx, state)
        || server_manage::dev_open(name, args, window, cx, state)
        || voice_dialogs::dev_open(name, args, window, cx, state)
        || plus::dev_open(name, args, window, cx, state)
        || plus_wings::dev_open(name, args, window, cx, state)
        || crop::dev_open(name, args, window, cx, state)
}

use gpui::{
    App, ClipboardItem, Entity, FontWeight, IntoElement, ParentElement, Render, SharedString,
    Styled, Window, div, prelude::FluentBuilder, px,
};
use gpui_component::WindowExt as _;

use super::colors;

pub use channel::{create_channel, create_group, delete_channel, edit_channel};
pub use server::{add_server, create_invite, invite_preview, join_server, leave_server};

/// Opens `view` in a dialog with an optional title.
pub fn show<V: Render>(
    window: &mut Window,
    cx: &mut App,
    title: Option<String>,
    width: f32,
    view: Entity<V>,
) {
    #[cfg(windows)]
    if crate::ui::activity::full::here(window) {
        return crate::ui::activity::full::leave_first(window, cx, move |window, cx| {
            show(window, cx, title, width, view)
        });
    }
    // MotionPresence area "modals": follows the Animations switch
    let motion_entrance = crate::ui::kit::presence::dialog_entrance(cx);
    window.open_dialog(cx, move |dialog, window, cx| {
        let dialog = dialog.entrance(motion_entrance);
        // (lane screens) never wider than the window less 16 px a side
        let dialog = dialog.w(px(crate::ui::screens::dialog_width(width, window)));
        // (lane kit, review item 2) the web's Dialog shell: surface, border,
        // radius and lift of `frame::open`; a titled dialog gets the shell's
        // header, so the X sits at the reading end (left in Arabic) and never
        // over the title.
        let dialog = frame::shell(dialog, cx);
        match &title {
            Some(t) => dialog.p_0().close_button(false).child(
                frame::Frame::new("modal-show")
                    .title(SharedString::from(t.clone()))
                    .child(view.clone()),
            ),
            None => dialog.child(view.clone()),
        }
    });
}

/// The dialog that development commands (`dlg <cmd> [arg]`) drive.
type DevTarget = Box<dyn Fn(&str, &str, &mut Window, &mut App)>;
#[derive(Default)]
struct DevDialog(Option<std::rc::Rc<DevTarget>>);
impl gpui::Global for DevDialog {}

/// Points development commands at a dialog (debug builds use it).
pub fn set_dev_target(cx: &mut App, f: impl Fn(&str, &str, &mut Window, &mut App) + 'static) {
    cx.set_global(DevDialog(Some(std::rc::Rc::new(Box::new(f)))));
}

//// Sends a development command to the dialog opened last.
#[cfg(debug_assertions)]
pub fn dev_dialog(cmd: &str, arg: &str, window: &mut Window, cx: &mut App) {
    let target = cx.try_global::<DevDialog>().and_then(|d| d.0.clone());
    if let Some(f) = target {
        f(cmd, arg, window, cx);
    }
}

/// Registers a dialog view as the development target.
pub fn dev_view<V: 'static>(
    cx: &mut App,
    view: &Entity<V>,
    f: fn(&mut V, &str, &str, &mut Window, &mut gpui::Context<V>),
) {
    // weak, and only in debug builds: a strong handle here kept the last
    // dialog alive after it closed, in release builds too. The screen-share
    // picker then went on listing and capturing every screen and window
    // every 3 s for the whole call (27.0.0: +60-90 MB and dozens of driver
    // threads).
    #[cfg(debug_assertions)]
    {
        let view = view.downgrade();
        set_dev_target(cx, move |cmd, arg, window, cx| {
            let _ = view.update(cx, |v, cx| f(v, cmd, arg, window, cx));
        });
    }
    #[cfg(not(debug_assertions))]
    let _ = (cx, view, f);
}

/// Runs a core API call off the UI thread and hands the result (or the
/// error in the person's language) back to a dialog view, with its window
/// (to close itself or open the next dialog).
pub fn call<V, T, Fut>(
    state: &Entity<crate::state::AppState>,
    window: &Window,
    cx: &mut gpui::Context<V>,
    call: impl FnOnce(zrzur_core::Api) -> Fut,
    done: impl FnOnce(&mut V, Result<T, String>, &mut Window, &mut gpui::Context<V>) + 'static,
) where
    V: 'static,
    T: Send + 'static,
    Fut: std::future::Future<Output = Result<T, zrzur_core::ApiError>> + Send + 'static,
{
    let Some(api) = state.read(cx).api.clone() else {
        return;
    };
    let fut = call(api);
    cx.spawn_in(window, async move |this, cx| {
        let result = match crate::runtime::run(fut).await {
            Ok(Ok(v)) => Ok(v),
            Ok(Err(e)) => Err(error_message(&e)),
            Err(e) => Err(e.to_string()),
        };
        let _ = this.update_in(cx, |view, window, cx| done(view, result, window, cx));
    })
    .detach();
}

/// An API error in the person's language: the server limits with their
/// numbers (as the web's `errors.tsx` words them), else the usual text.
pub fn error_message(e: &zrzur_core::ApiError) -> String {
    if let zrzur_core::ApiError::Server { error, .. } = e
        && let Ok(v) = serde_json::to_value(error)
    {
        let num = |k: &str| v.get(k).and_then(|x| x.as_i64()).unwrap_or(0);
        match v.get("type").and_then(|x| x.as_str()) {
            Some("TooManyServerCreations") if num("days") == 1 => {
                return zrzur_i18n::t_args(
                    "You've made {max} servers today, the most for one day. Try again tomorrow.",
                    &[("max", num("max").into())],
                );
            }
            Some("TooManyServerCreations") => {
                return zrzur_i18n::t_args(
                    "You've made {max} servers this week, the most for one week. Try again in a few days.",
                    &[("max", num("max").into())],
                );
            }
            // a crest from a list newer than the server's
            Some("TeamInvalid")
                if v.get("field")
                    .and_then(|x| x.as_str())
                    .is_some_and(|f| f.starts_with("crest.")) =>
            {
                return zrzur_i18n::t(
                    "The server doesn't know this crest yet. Choose another one for now.",
                )
                .into_owned();
            }
            // (lane features) web errors.tsx `TeamConflict`, by its reason
            // (a team chat's members follow the team: adding to it is refused)
            Some("TeamConflict") => {
                let key = match v.get("reason").and_then(|x| x.as_str()).unwrap_or_default() {
                    "already_member" => "You're already in this team.",
                    "not_member" => "This person isn't in the team.",
                    "pending" => "There's already a request waiting.",
                    "refused_recently" => "This team said no recently. Try again later.",
                    "expired" => "This request has expired.",
                    "not_pending" => "This request was already answered.",
                    "captain_must_hand_over" => "Make someone else captain before you leave.",
                    "not_recruiting" => "This team isn't looking for players right now.",
                    "confirm_name" => "Type the team's name to confirm.",
                    "team_chat" => "The team chat couldn't be changed.",
                    "server_has_team" => "This server already has a team.",
                    "team_server_fixed" => "A team stays with its server.",
                    "captain_is_server_owner" => {
                        "Only the server's owner can be the team's captain."
                    }
                    "home_required" => {
                        "This team's home server is gone. Pick a new home server first."
                    }
                    _ => "This can't be done right now.",
                };
                return zrzur_i18n::t(key).into_owned();
            }
            Some("TooManyCommands") => {
                return zrzur_i18n::t_args(
                    "An app can have up to {max} commands.",
                    &[("max", num("max").into())],
                );
            }
            Some("TooManyOwnedServers") => {
                return zrzur_i18n::t_args(
                    "You own {max} servers, the most one person can own. Delete one or give it to someone else first.",
                    &[("max", num("max").into())],
                );
            }
            _ => {}
        }
    }
    crate::errors::error_text(e)
}

/// The row of buttons at the end of a dialog.
pub fn footer() -> gpui::Div {
    crate::ui::kit::hrow()
        .w_full()
        .pt_4()
        .gap_2()
        .map(crate::ui::kit::justify_row_end)
}

/// A field's label above it.
pub fn label(cx: &App, text: impl Into<SharedString>) -> impl IntoElement {
    let p = colors(cx);
    div()
        .pb_1()
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(p.fg_secondary)
        .child(text.into())
}

/// An error line inside a dialog.
pub fn error_line(cx: &App, error: Option<&String>) -> impl IntoElement {
    let p = colors(cx);
    div().when_some(error.cloned(), |d, e| {
        d.pt_2().text_sm().text_color(p.error).child(e)
    })
}

/// A Lingui rich message as plain text: `<0/>` becomes a line break and
/// `<0>…</0>` keeps its words.
pub fn plain(message: &str) -> String {
    use zrzur_i18n::RichNode;
    fn walk(nodes: &[RichNode], out: &mut String) {
        for n in nodes {
            match n {
                RichNode::Text(t) => out.push_str(t),
                RichNode::Element {
                    children,
                    self_closing,
                    ..
                } => {
                    if *self_closing {
                        out.push('\n');
                    } else {
                        walk(children, out);
                    }
                }
            }
        }
    }
    let mut out = String::new();
    walk(&zrzur_i18n::parse_rich(message), &mut out);
    out
}

pub fn copy(cx: &mut App, text: impl Into<String>) {
    cx.write_to_clipboard(ClipboardItem::new_string(text.into()));
}

/// Where invite links point: the web's `VITE_INVITE_ORIGIN` (zrzur.cc in
/// Zrzur's builds), short form `https://zrzur.cc/<code>`.
pub fn invite_origin() -> String {
    // (secfix) another address only in a development build
    std::env::var("ZRZUR_INVITE_ORIGIN")
        .ok()
        .filter(|s| cfg!(debug_assertions) && !s.trim().is_empty())
        .unwrap_or_else(|| "https://zrzur.cc".into())
}

/// The web app's address, for channel links (`instance.href`).
pub fn app_origin() -> String {
    // (secfix) another address only in a development build
    std::env::var("ZRZUR_APP_ORIGIN")
        .ok()
        .filter(|s| cfg!(debug_assertions) && !s.trim().is_empty())
        .unwrap_or_else(|| "https://zrzur.com".into())
}

/// The link of an invite code (the web's `getInviteLink`).
pub fn invite_link(code: &str) -> String {
    crate::ui::own_links::invite(code)
}

fn is_invite_code(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 32
        && value
            .split('-')
            .all(|part| !part.is_empty() && part.chars().all(|c| c.is_ascii_alphanumeric()))
}

/// An invite code from what someone typed: a code, `…/invite/<code>`, or the
/// short form on zrzur.cc or the invite origin (the web's `parseInviteCode`).
pub fn parse_invite_code(raw: &str) -> Option<String> {
    let input = raw.trim();
    if is_invite_code(input) {
        return Some(input.to_owned());
    }
    let rest = input
        .strip_prefix("https://")
        .or_else(|| input.strip_prefix("http://"))?;
    let rest = rest.split(['?', '#']).next().unwrap_or_default();
    let mut parts = rest.split('/').filter(|s| !s.is_empty());
    let host = parts.next()?.trim_start_matches("www.").to_owned();
    let segments: Vec<&str> = parts.collect();
    let last = *segments.last()?;
    if !is_invite_code(last) {
        return None;
    }
    let origin = invite_origin();
    let origin_host = origin
        .trim_start_matches("https://")
        .trim_start_matches("http://")
        .split('/')
        .next()
        .unwrap_or_default()
        .trim_start_matches("www.")
        .to_owned();
    if segments.len() == 1 && (host == "zrzur.cc" || host == origin_host) {
        return Some(last.to_owned());
    }
    if segments.len() >= 2 && segments[segments.len() - 2] == "invite" {
        return Some(last.to_owned());
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invite_codes() {
        assert_eq!(parse_invite_code("abc123").as_deref(), Some("abc123"));
        assert_eq!(
            parse_invite_code(" https://zrzur.cc/abc123/ ").as_deref(),
            Some("abc123")
        );
        assert_eq!(
            parse_invite_code("https://zrzur.com/invite/AbC9?x=1").as_deref(),
            Some("AbC9")
        );
        assert_eq!(parse_invite_code("https://example.com/abc"), None);
        assert_eq!(parse_invite_code("invite/abc123"), None);
        assert_eq!(parse_invite_code("../x"), None);
    }

    #[test]
    fn rich_to_plain() {
        assert_eq!(plain("a<0/>b"), "a\nb");
        assert_eq!(plain("I agree to <0>rules</0>"), "I agree to rules");
    }
}

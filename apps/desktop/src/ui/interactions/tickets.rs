//! `ticketActions.ts`: the buttons and menus of a ticket panel or a
//! ticket's message (`zt:*`) run in the app, never through a bot.
//! - `zt:open:<kind>` (button) or `zt:open` (menu, the value is the kind):
//!   the member's open ticket when the server allows one; else a ticket of
//!   that kind at once, or the "Open a ticket" dialog when a kind must be
//!   chosen or the kind has a form
//! - `zt:close`, `zt:claim`, `zt:transcript`, `zt:remind`, `zt:reopen`,
//!   `zt:delete` or the `zt:actions` menu: in the ticket the message is in

use gpui::{App, Entity, Window};
use serde_json::{Value, json};
use zrzur_core::models as v0;
use zrzur_i18n::t;

use crate::state::{AppState, Route};
use crate::ui::pages::tickets::ticket_of;

/// The author of messages the server posts itself (ticket panels, welcomes)
pub const SYSTEM_AUTHOR: &str = "00000000000000000000000000";

thread_local! {
    /// Servers where a ticket is being opened now
    static OPENING: std::cell::RefCell<std::collections::HashSet<String>> = Default::default();
}

/// Ids the app handles itself: no bot involved
pub fn is_ticket_action(custom_id: &str) -> bool {
    custom_id.starts_with("zt:")
}

/// The action a click means: `zt:actions` takes it from the picked value
pub fn action_of(custom_id: &str, values: Option<&[String]>) -> String {
    if custom_id == "zt:actions" {
        format!(
            "zt:{}",
            values
                .and_then(|v| v.first())
                .map(String::as_str)
                .unwrap_or_default()
        )
    } else {
        custom_id.to_owned()
    }
}

/// The kind a `zt:open` asks for: the menu's value or the button's suffix
pub fn kind_of(action: &str, values: Option<&[String]>) -> Option<String> {
    if action == "zt:open" {
        values
            .and_then(|v| v.first())
            .cloned()
            .filter(|k| !k.is_empty())
    } else {
        action
            .strip_prefix("zt:open:")
            .map(str::to_owned)
            .filter(|k| !k.is_empty())
    }
}

/// `runTicketAction`. True when `custom_id` was a ticket action (handled
/// here, whatever came of it).
pub fn run(
    state: &Entity<AppState>,
    channel: &str,
    custom_id: &str,
    values: Option<&[String]>,
    window: &mut Window,
    cx: &mut App,
) -> bool {
    if !is_ticket_action(custom_id) {
        return false;
    }
    let action = action_of(custom_id, values);
    if action == "zt:open" || action.starts_with("zt:open:") {
        let server = match state.read(cx).store.channels.get(channel) {
            Some(v0::Channel::TextChannel { server, .. }) => server.clone(),
            _ => return true,
        };
        open(state, &server, kind_of(&action, values), window, cx);
        return true;
    }
    let Some(tk) = ticket_of(state.read(cx), channel) else {
        return true;
    };
    let Some(api) = state.read(cx).api.clone() else {
        return true;
    };
    let me = state.read(cx).store.me.clone().unwrap_or_default();
    let (server, ch) = (tk.server.clone(), channel.to_owned());
    let call = |label: &'static str,
                cx: &mut App,
                f: std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<Value, zrzur_core::ApiError>> + Send>,
    >| {
        let st = state.downgrade();
        cx.spawn(async move |cx: &mut gpui::AsyncApp| {
            if let Ok(Err(e)) = crate::runtime::run(f).await {
                let _ = st.update(cx, |s, cx| s.show_error(crate::errors::error_text(&e), cx));
            }
            log::debug!("[tickets] {label} done");
        })
        .detach();
    };
    match action.as_str() {
        "zt:close" if !tk.closed => {
            crate::ui::modals::community::open_close_ticket(window, cx, state, channel);
        }
        "zt:claim" => {
            let claim = tk.claimed_by.as_deref() != Some(me.as_str());
            call(
                "claim",
                cx,
                Box::pin(async move { api.claim_ticket(&server, &ch, claim).await }),
            );
        }
        "zt:transcript" => crate::ui::pages::tickets::save_transcript(state, channel, cx),
        "zt:remind" => call(
            "remind",
            cx,
            Box::pin(async move { api.remind_ticket(&server, &ch).await }),
        ),
        "zt:reopen" if tk.closed => call(
            "reopen",
            cx,
            Box::pin(async move { api.reopen_ticket(&server, &ch).await }),
        ),
        "zt:delete" => {
            crate::ui::modals::channel::open_delete_channel(window, cx, state, channel);
        }
        _ => {}
    }
    true
}

/// The server's ticket settings as sent (kinds, forms, `max_open`)
fn tickets_json(s: &AppState, server: &str) -> Option<Value> {
    serde_json::to_value(s.store.servers.get(server)?)
        .ok()?
        .get("tickets")
        .cloned()
        .filter(|t| t.is_object())
}

/// A form to fill first: the kind's, else the server's
fn has_form(tickets: &Value, kind: Option<&str>) -> bool {
    let form = kind
        .and_then(|k| {
            tickets["types"]
                .as_array()?
                .iter()
                .find(|t| t["id"] == k)
                .map(|t| t["form"].clone())
        })
        .filter(|f| f.is_object())
        .unwrap_or_else(|| tickets["form"].clone());
    form["components"].as_array().is_some_and(|c| !c.is_empty())
}

/// The member's open ticket, when the server allows one at a time
/// (`toOpenTicket`)
fn existing(s: &AppState, server: &str, max_open: u64) -> Option<String> {
    if max_open.max(1) > 1 {
        return None;
    }
    let me = s.store.me.clone()?;
    s.store
        .servers
        .get(server)?
        .channels
        .iter()
        .find(|id| ticket_of(s, id).is_some_and(|t| !t.closed && t.opener == me))
        .cloned()
}

fn open(
    state: &Entity<AppState>,
    server: &str,
    kind: Option<String>,
    window: &mut Window,
    cx: &mut App,
) {
    let s = state.read(cx);
    let tickets = tickets_json(s, server).unwrap_or(Value::Null);
    let kinds: Vec<String> = tickets["types"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|t| t["id"].as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    let already =
        t("You already have an open ticket: here it is. Close it to open a new one.").into_owned();
    if let Some(channel) = existing(s, server, tickets["max_open"].as_u64().unwrap_or(0)) {
        let server = server.to_owned();
        state.update(cx, |s, cx| {
            s.navigate(Route::Channel { server, channel }, cx)
        });
        crate::ui::kit::snackbar::notify(already, cx);
        return;
    }
    let chosen = kind
        .clone()
        .or_else(|| (kinds.len() == 1).then(|| kinds[0].clone()));
    // a kind to choose, or a form to fill: the dialog
    if (chosen.is_none() && !kinds.is_empty()) || has_form(&tickets, chosen.as_deref()) {
        crate::ui::modals::community::open_open_ticket(window, cx, state, server, chosen);
        return;
    }
    let Some(api) = s.api.clone() else { return };
    // `nativeBusy`: a double click opens one ticket
    if !OPENING.with(|o| o.borrow_mut().insert(server.to_owned())) {
        return;
    }
    let body = match &chosen {
        Some(k) => json!({ "kind": k }),
        None => json!({}),
    };
    let (st, server) = (state.downgrade(), server.to_owned());
    let asked = chrono::Utc::now().timestamp_millis();
    cx.spawn(async move |cx: &mut gpui::AsyncApp| {
        let sv = server.clone();
        let r = crate::runtime::run(async move { api.open_server_ticket(&sv, &body).await }).await;
        OPENING.with(|o| o.borrow_mut().remove(&server));
        let _ = st.update(cx, |s, cx| match r {
            Ok(Ok(channel)) => {
                let id = channel["_id"].as_str().unwrap_or_default().to_owned();
                // the server answers with the member's open ticket when they
                // have one, made well before this request: say so
                let old = crate::ui::time::ulid_ms(&id) < asked - 60_000;
                if let Ok(ch) = serde_json::from_value::<v0::Channel>(channel) {
                    s.upsert_channel(ch, cx);
                }
                s.navigate(
                    Route::Channel {
                        server,
                        channel: id,
                    },
                    cx,
                );
                if old {
                    crate::ui::kit::snackbar::notify(already, cx);
                }
            }
            Ok(Err(e)) => s.show_error(crate::errors::error_text(&e), cx),
            Err(_) => {}
        });
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_actions_menu_takes_its_value() {
        let picked = vec!["claim".to_owned()];
        assert_eq!(action_of("zt:actions", Some(&picked)), "zt:claim");
        assert_eq!(action_of("zt:close", None), "zt:close");
        assert!(is_ticket_action("zt:open") && !is_ticket_action("ticket:open"));
    }

    #[test]
    fn the_kind_comes_from_the_button_or_the_menu() {
        let picked = vec!["bug".to_owned()];
        assert_eq!(kind_of("zt:open", Some(&picked)), Some("bug".into()));
        assert_eq!(kind_of("zt:open:help", None), Some("help".into()));
        assert_eq!(kind_of("zt:open", None), None);
        assert_eq!(kind_of("zt:open:", None), None);
    }

    #[test]
    fn a_form_on_the_kind_or_the_server() {
        let with_kind_form = json!({ "types": [{ "id": "a", "form": { "components": [{ "type": "TextInput" }] } }] });
        assert!(has_form(&with_kind_form, Some("a")));
        assert!(!has_form(&with_kind_form, Some("b")));
        let server_form = json!({ "form": { "components": [{ "type": "TextInput" }] } });
        assert!(has_form(&server_form, None));
        assert!(!has_form(&json!({}), None));
    }
}

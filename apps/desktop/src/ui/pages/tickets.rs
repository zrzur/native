//! (lane pages) A ticket's actions, ported from `src/interface/tickets`:
//!
//! | web                                   | here                     |
//! |---------------------------------------|--------------------------|
//! | `TicketAction.tsx` `TicketAction` (icons in a computer's header) | [`ticket_actions`] |
//! | `TicketAction.tsx` `TicketMenuItems` (the rows of a menu) | [`ticket_menu_items`] + [`run_ticket_action`] |
//! | `transcript.ts` `transcriptLine`, `ticketTranscript`, `saveText` | [`transcript_line`], [`save_transcript`] |
//!
//! Routes: `PUT|DELETE /servers/:s/tickets/:c/claim`, `POST …/reopen`,
//! `POST …/remind`, `GET /channels/:c/messages`.

use chrono::{DateTime, Utc};
use gpui::{
    AnyElement, App, Entity, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window, div, px,
};
use serde_json::Value;
use zrzur_i18n::t;

use super::super::home_kit::{hrow, tok};
use crate::state::AppState;

/// What a ticket channel says about itself (`channel.ticket`).
#[derive(Clone, Debug, Default)]
pub struct TicketInfo {
    pub server: String,
    pub name: String,
    pub description: Option<String>,
    pub opener: String,
    pub claimed_by: Option<String>,
    pub closed: bool,
    pub kind: Option<String>,
}

/// The ticket of a channel, if it is one.
pub fn ticket_of(s: &AppState, channel: &str) -> Option<TicketInfo> {
    let v = serde_json::to_value(s.store.channels.get(channel)?).ok()?;
    let tk = v.get("ticket").filter(|t| t.is_object())?;
    let str_of = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).map(str::to_owned);
    Some(TicketInfo {
        server: str_of(&v, "server")?,
        name: str_of(&v, "name").unwrap_or_default(),
        description: str_of(&v, "description"),
        opener: str_of(tk, "opener").unwrap_or_default(),
        claimed_by: str_of(tk, "claimed_by"),
        closed: tk.get("closed").and_then(Value::as_bool).unwrap_or(false),
        kind: str_of(tk, "kind"),
    })
}

/// One action of a ticket.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TicketAction {
    Claim,
    Unclaim,
    Remind,
    Save,
    Close,
    Reopen,
    Delete,
}

impl TicketAction {
    pub fn label(self) -> String {
        match self {
            TicketAction::Claim => t("Take ticket"),
            TicketAction::Unclaim => t("Give back"),
            TicketAction::Remind => t("Remind the member"),
            TicketAction::Save => t("Save the conversation"),
            TicketAction::Close => t("Close ticket"),
            TicketAction::Reopen => t("Reopen ticket"),
            TicketAction::Delete => t("Delete ticket"),
        }
        .into_owned()
    }

    /// The drawn icon (`clipboard-check`, `arrow-u-up-left`, … in the web).
    pub fn icon(self) -> gpui_kit_assets::IconName {
        use gpui_kit_assets::IconName as L;
        match self {
            TicketAction::Claim => L::ListChecks,
            TicketAction::Unclaim => L::Undo2,
            TicketAction::Remind => L::Bell,
            TicketAction::Save => L::FileText,
            TicketAction::Close => L::CircleX,
            TicketAction::Reopen => L::LockOpen,
            TicketAction::Delete => L::Trash,
        }
    }

    pub fn danger(self) -> bool {
        self == TicketAction::Delete
    }
}

/// `TicketMenuItems`: which actions you have on this ticket, in order
/// (`None` stands for the divider before Close/Reopen).
pub fn ticket_menu_items(s: &AppState, channel: &str) -> Vec<Option<TicketAction>> {
    let Some(tk) = ticket_of(s, channel) else {
        return vec![];
    };
    let me = s.store.me().map(|u| u.id.clone()).unwrap_or_default();
    let mine = tk.opener == me;
    let mut out = vec![];
    if !tk.closed && !mine {
        out.push(Some(if tk.claimed_by.as_deref() == Some(me.as_str()) {
            TicketAction::Unclaim
        } else {
            TicketAction::Claim
        }));
        out.push(Some(TicketAction::Remind));
    }
    out.push(Some(TicketAction::Save));
    out.push(None);
    if tk.closed {
        out.push(Some(TicketAction::Reopen));
        let manage = zrzur_core::permissions::has(
            zrzur_core::permissions::channel_permissions(&s.store, channel),
            zrzur_core::permissions::Permission::ManageChannel,
        );
        if !mine || manage {
            out.push(Some(TicketAction::Delete));
        }
    } else {
        out.push(Some(TicketAction::Close));
    }
    out
}

/// Runs one action (the web's `run`): errors go to the app's error toast.
pub fn run_ticket_action(
    state: &Entity<AppState>,
    channel: &str,
    action: TicketAction,
    window: &mut Window,
    cx: &mut App,
) {
    let Some(tk) = ticket_of(state.read(cx), channel) else {
        return;
    };
    let request = match action {
        TicketAction::Claim
        | TicketAction::Unclaim
        | TicketAction::Reopen
        | TicketAction::Remind => Some(action),
        TicketAction::Close => {
            crate::ui::modals::community::open_close_ticket(window, cx, state, channel);
            None
        }
        TicketAction::Delete => {
            crate::ui::modals::channel::delete_channel(window, cx, state, channel);
            None
        }
        TicketAction::Save => {
            save_transcript(state, channel, cx);
            None
        }
    };
    let Some(action) = request else { return };
    let (server, channel) = (tk.server.clone(), channel.to_owned());
    let Some(api) = state.read(cx).api.clone() else {
        return;
    };
    let st = state.clone();
    cx.spawn(async move |cx: &mut gpui::AsyncApp| {
        let r = crate::runtime::run(async move {
            match action {
                TicketAction::Claim => api.claim_ticket(&server, &channel, true).await,
                TicketAction::Unclaim => api.claim_ticket(&server, &channel, false).await,
                TicketAction::Reopen => api.reopen_ticket(&server, &channel).await,
                _ => api.remind_ticket(&server, &channel).await,
            }
        })
        .await;
        let error = match r {
            Ok(Ok(_)) => None,
            Ok(Err(e)) => Some(e.to_string()),
            Err(e) => Some(e.to_string()),
        };
        if let Some(e) = error {
            let _ = cx.update(|cx| st.update(cx, |s, cx| s.show_error(e, cx)));
        }
    })
    .detach();
}

/// `transcriptLine`
pub fn transcript_line(
    at: DateTime<Utc>,
    author: &str,
    content: &str,
    attachments: usize,
) -> String {
    let time = at.format("%Y-%m-%d %H:%M");
    let files = if attachments > 0 {
        format!(" [{attachments} file(s)]")
    } else {
        String::new()
    };
    format!(
        "[{time}] {author}: {}{files}",
        content.replace("\r\n", "\n").replace('\n', "\n    ")
    )
}

/// The milliseconds in a ULID (a message id).
fn ulid_ms(id: &str) -> i64 {
    const ALPHABET: &str = "0123456789ABCDEFGHJKMNPQRSTVWXYZ";
    id.chars().take(10).fold(0i64, |acc, c| {
        acc * 32 + ALPHABET.find(c.to_ascii_uppercase()).unwrap_or(0) as i64
    })
}

/// `ticketTranscript` + `saveText`: the ticket's messages as plain text,
/// oldest first (at most 1000), saved where the person chooses.
pub fn save_transcript(state: &Entity<AppState>, channel: &str, cx: &mut App) {
    let Some(tk) = ticket_of(state.read(cx), channel) else {
        return;
    };
    let Some(api) = state.read(cx).api.clone() else {
        return;
    };
    let ch = channel.to_owned();
    let dir = dirs::download_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_default();
    // the name is the channel's, cleaned for every system
    let clean: String = tk
        .name
        .chars()
        .map(|c| {
            if matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control() {
                '-'
            } else {
                c
            }
        })
        .collect();
    let rx = cx.prompt_for_new_path(
        &dir,
        Some(&format!(
            "{}.txt",
            if clean.trim().is_empty() {
                "ticket"
            } else {
                clean.trim()
            }
        )),
    );
    let st = state.clone();
    cx.spawn(async move |cx: &mut gpui::AsyncApp| {
        let Ok(Ok(Some(path))) = rx.await else { return };
        let fetched = crate::runtime::run(async move {
            let mut lines: Vec<String> = vec![];
            let mut before: Option<String> = None;
            for _ in 0..10 {
                let page: Value = api.messages_page_json(&ch, 100, before.as_deref()).await?;
                let (messages, users) = match &page {
                    Value::Array(a) => (a.clone(), vec![]),
                    v => (
                        v.get("messages")
                            .and_then(Value::as_array)
                            .cloned()
                            .unwrap_or_default(),
                        v.get("users")
                            .and_then(Value::as_array)
                            .cloned()
                            .unwrap_or_default(),
                    ),
                };
                for m in &messages {
                    let id = m.get("_id").and_then(Value::as_str).unwrap_or_default();
                    let at =
                        DateTime::<Utc>::from_timestamp_millis(ulid_ms(id)).unwrap_or_default();
                    let author_id = m.get("author").and_then(Value::as_str).unwrap_or("?");
                    let user = users
                        .iter()
                        .find(|u| u.get("_id").and_then(Value::as_str) == Some(author_id));
                    let author = user
                        .and_then(|u| u.get("display_name").or_else(|| u.get("username")))
                        .and_then(Value::as_str)
                        .or_else(|| {
                            m.get("masquerade")
                                .and_then(|x| x.get("name"))
                                .and_then(Value::as_str)
                        })
                        .unwrap_or(author_id);
                    let content = m
                        .get("content")
                        .and_then(Value::as_str)
                        .filter(|c| !c.is_empty())
                        .or_else(|| {
                            m.get("system")
                                .and_then(|x| x.get("content"))
                                .and_then(Value::as_str)
                        })
                        .unwrap_or_default();
                    let files = m
                        .get("attachments")
                        .and_then(Value::as_array)
                        .map_or(0, |a| a.len());
                    lines.push(transcript_line(at, author, content, files));
                }
                if messages.len() < 100 {
                    break;
                }
                before = messages
                    .last()
                    .and_then(|m| m.get("_id"))
                    .and_then(Value::as_str)
                    .map(str::to_owned);
            }
            Ok::<_, zrzur_core::ApiError>(lines)
        })
        .await;
        match fetched {
            Ok(Ok(mut lines)) => {
                lines.reverse();
                let mut head = vec![match &tk.kind {
                    Some(k) => format!("{} ({k})", tk.name),
                    None => tk.name.clone(),
                }];
                if let Some(d) = tk.description.as_ref().filter(|d| !d.is_empty()) {
                    head.push(d.clone());
                }
                head.push(String::new());
                let text = head.into_iter().chain(lines).collect::<Vec<_>>().join("\n") + "\n";
                let _ = std::fs::write(path, text);
            }
            Ok(Err(e)) => {
                let e = e.to_string();
                let _ = cx.update(|cx| st.update(cx, |s, cx| s.show_error(e, cx)));
            }
            Err(e) => {
                let e = e.to_string();
                let _ = cx.update(|cx| st.update(cx, |s, cx| s.show_error(e, cx)));
            }
        }
    })
    .detach();
}

/// `TicketAction`: one icon each in a computer's channel header, with its
/// name as a tooltip.
pub fn ticket_actions(state: &Entity<AppState>, channel: &str, cx: &App) -> Option<AnyElement> {
    let items = ticket_menu_items(state.read(cx), channel);
    if items.is_empty() {
        return None;
    }
    let mut row = hrow().gap(px(2.)).items_center();
    for action in items.into_iter().flatten() {
        let (st, ch) = (state.clone(), channel.to_owned());
        let label = action.label();
        let color = if action.danger() {
            tok::danger()
        } else {
            tok::icon_neutral()
        };
        row = row.child(
            div()
                .id(SharedString::from(format!("ticket-{action:?}")))
                .size(px(32.))
                .rounded(px(8.))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(|d| d.bg(tok::nav_hover()))
                .tooltip(crate::ui::kit::tooltip::tooltip(label.clone()))
                .on_click(move |_, window, cx| run_ticket_action(&st, &ch, action, window, cx))
                .child(
                    gpui_component::Icon::new(action.icon())
                        .size(px(20.))
                        .text_color(color),
                ),
        );
    }
    Some(row.into_any_element())
}

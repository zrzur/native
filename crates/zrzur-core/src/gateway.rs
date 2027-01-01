//! The events socket (bonfire): sign in, keep alive, resume after a drop,
//! reconnect with backoff. Hands every server event to the caller in order.
//!
//! Protocol (backend `crates/bonfire`): connect with
//! `?version=1&format=json&resumable=true[&ready=…]`, send `Authenticate`
//! (or `Resume { session_id, seq }` after a drop), ping every 30 s.
//! Frames are `{...event, "seq": n}`.

use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message as WsMessage;

use zrzur_types::{ClientMessage, EventV1, Ping, parse_frame};

/// What the socket tells the rest of the client.
#[derive(Debug)]
pub enum GatewayEvent {
    /// Trying to connect (attempt number, from 0).
    Connecting(u32),
    /// A server event, in order. `Bulk` is already unpacked.
    Event(Box<EventV1>),
    /// The session was resumed: missed events were replayed before this.
    Resumed,
    /// The connection dropped; a reconnect follows after `retry_in`.
    Disconnected { reason: String, retry_in: Duration },
    /// The server ended the session (signed out elsewhere, token revoked).
    /// The socket stops.
    LoggedOut,
}

/// Which parts of `Ready` to ask for (`ready=` query). `None` means the
/// server's defaults.
#[derive(Clone, Debug, Default)]
pub struct ReadyFields {
    pub fields: Option<Vec<String>>,
    /// A bot's gateway intents ([`Intents`] bits, `?intents=`); `None`: the
    /// server's default (every intent that needs no approval). People's
    /// sessions ignore it.
    pub intents: Option<u64>,
}

/// A bot's gateway intents: what it receives. The privileged ones
/// (`MESSAGE_CONTENT`, `SERVER_MEMBERS`, `PRESENCE`) must be switched on for
/// the bot by its owner first, or the server closes the socket (4014).
pub use crate::models::GatewayIntents as Intents;

impl ReadyFields {
    /// Everything the desktop app shows at start, like the web client.
    pub fn app() -> Self {
        let fields = [
            "users",
            "servers",
            "channels",
            "members",
            "emojis",
            "voice_states",
            "channel_unreads",
            "policy_changes",
        ];
        Self {
            fields: Some(fields.iter().map(|s| s.to_string()).collect()),
            intents: None,
        }
    }

    /// The server's defaults (no `ready=` query): what a bot gets.
    pub fn server_default() -> Self {
        Self {
            fields: None,
            intents: None,
        }
    }

    /// Only these parts (`users`, `servers`, `channels`, `members`, `emojis`,
    /// `voice_states`, `channel_unreads`, `policy_changes`, …).
    pub fn only<S: Into<String>>(fields: impl IntoIterator<Item = S>) -> Self {
        Self {
            fields: Some(fields.into_iter().map(Into::into).collect()),
            intents: None,
        }
    }

    /// The same parts, for a bot asking for these intents
    /// (`Intents::DEFAULT | Intents::MESSAGE_CONTENT`).
    pub fn with_intents(mut self, intents: u64) -> Self {
        self.intents = Some(intents);
        self
    }

    fn query(&self) -> String {
        let mut q = match &self.fields {
            None => String::new(),
            Some(f) => f.iter().map(|x| format!("&ready={x}")).collect(),
        };
        if let Some(i) = self.intents {
            q.push_str(&format!("&intents={i}"));
        }
        q
    }
}

/// Sends messages to the server over the live socket.
#[derive(Clone)]
pub struct GatewayHandle {
    tx: mpsc::UnboundedSender<Outgoing>,
}

enum Outgoing {
    Message(ClientMessage),
    Stop,
}

impl GatewayHandle {
    pub fn send(&self, message: ClientMessage) {
        let _ = self.tx.send(Outgoing::Message(message));
    }

    pub fn begin_typing(&self, channel: &str) {
        self.send(ClientMessage::BeginTyping {
            channel: channel.into(),
        });
    }

    pub fn end_typing(&self, channel: &str) {
        self.send(ClientMessage::EndTyping {
            channel: channel.into(),
        });
    }

    pub fn activity_here(&self, channel: &str, session: &str) {
        self.send(ClientMessage::ActivityHere {
            channel: channel.into(),
            session: session.into(),
        });
    }

    pub fn subscribe(&self, server: &str) {
        self.send(ClientMessage::Subscribe {
            server_id: server.into(),
        });
    }

    /// Closes the socket for good.
    pub fn stop(&self) {
        let _ = self.tx.send(Outgoing::Stop);
    }
}

/// Backoff after the n-th failed attempt: 1, 2, 4, 8, 16, 30 s, with jitter.
pub fn backoff(attempt: u32) -> Duration {
    let base = 1u64 << attempt.min(5);
    let secs = base.min(30);
    let jitter = (std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_millis())
        .unwrap_or(0)
        % 500) as u64;
    Duration::from_millis(secs * 1000 + jitter)
}

/// The socket address with a path, so the query attaches to `/`
/// (`ws://host:1234` → `ws://host:1234/`; `wss://h/events` stays).
pub fn socket_base(ws_url: &str) -> String {
    let after_scheme = ws_url.split_once("://").map(|(_, r)| r).unwrap_or(ws_url);
    if after_scheme.contains('/') {
        ws_url.to_owned()
    } else {
        format!("{ws_url}/")
    }
}

/// Starts the socket on the current tokio runtime.
pub fn spawn(
    ws_url: &str,
    token: &str,
    ready: ReadyFields,
) -> (GatewayHandle, mpsc::UnboundedReceiver<GatewayEvent>) {
    let (out_tx, out_rx) = mpsc::unbounded_channel();
    let (ev_tx, ev_rx) = mpsc::unbounded_channel();
    let url = format!(
        "{}?version=1&format=json&resumable=true{}",
        socket_base(ws_url),
        ready.query()
    );
    tokio::spawn(run(url, token.to_owned(), out_rx, ev_tx));
    (GatewayHandle { tx: out_tx }, ev_rx)
}

struct Resume {
    session_id: String,
    seq: u64,
}

enum End {
    Stop,
    LoggedOut,
    Dropped(String),
}

async fn run(
    url: String,
    token: String,
    mut out_rx: mpsc::UnboundedReceiver<Outgoing>,
    ev_tx: mpsc::UnboundedSender<GatewayEvent>,
) {
    let mut resume: Option<Resume> = None;
    let mut attempt = 0u32;
    loop {
        let _ = ev_tx.send(GatewayEvent::Connecting(attempt));
        let end = session(&url, &token, &mut resume, &mut out_rx, &ev_tx, &mut attempt).await;
        match end {
            End::Stop => return,
            End::LoggedOut => {
                let _ = ev_tx.send(GatewayEvent::LoggedOut);
                return;
            }
            End::Dropped(reason) => {
                let wait = backoff(attempt);
                attempt = attempt.saturating_add(1);
                log::warn!("events socket dropped: {reason}; retry in {wait:?}");
                if ev_tx
                    .send(GatewayEvent::Disconnected {
                        reason,
                        retry_in: wait,
                    })
                    .is_err()
                {
                    return;
                }
                // Wait, but leave early if asked to stop.
                tokio::select! {
                    _ = tokio::time::sleep(wait) => {}
                    msg = out_rx.recv() => {
                        if matches!(msg, None | Some(Outgoing::Stop)) { return; }
                    }
                }
            }
        }
    }
}

async fn session(
    url: &str,
    token: &str,
    resume: &mut Option<Resume>,
    out_rx: &mut mpsc::UnboundedReceiver<Outgoing>,
    ev_tx: &mpsc::UnboundedSender<GatewayEvent>,
    attempt: &mut u32,
) -> End {
    let connect = tokio::time::timeout(
        Duration::from_secs(15),
        tokio_tungstenite::connect_async(url),
    );
    let ws = match connect.await {
        Ok(Ok((ws, _))) => ws,
        Ok(Err(e)) => return End::Dropped(e.to_string()),
        Err(_) => return End::Dropped("connect timed out".into()),
    };
    let (mut sink, mut stream) = ws.split();

    let hello = match resume {
        Some(r) => ClientMessage::Resume {
            token: token.into(),
            session_id: r.session_id.clone(),
            seq: r.seq,
        },
        None => ClientMessage::Authenticate {
            token: token.into(),
            intents: None,
            resumable: true,
        },
    };
    if let Err(e) = sink
        .send(WsMessage::text(
            serde_json::to_string(&hello).unwrap_or_default(),
        ))
        .await
    {
        return End::Dropped(e.to_string());
    }

    let mut ping = tokio::time::interval(Duration::from_secs(30));
    ping.tick().await;
    let mut last_seen = tokio::time::Instant::now();

    loop {
        tokio::select! {
            frame = stream.next() => {
                let text = match frame {
                    Some(Ok(WsMessage::Text(t))) => t.to_string(),
                    Some(Ok(WsMessage::Binary(b))) => String::from_utf8_lossy(&b).into_owned(),
                    Some(Ok(WsMessage::Close(c))) => {
                        return End::Dropped(c.map(|c| c.reason.to_string()).unwrap_or_else(|| "closed".into()));
                    }
                    Some(Ok(_)) => continue,
                    Some(Err(e)) => return End::Dropped(e.to_string()),
                    None => return End::Dropped("closed".into()),
                };
                last_seen = tokio::time::Instant::now();
                let (event, seq) = match parse_frame(&text) {
                    Ok(x) => x,
                    Err(e) => {
                        log::debug!("skipped frame: {e}");
                        continue;
                    }
                };
                if let (Some(seq), Some(r)) = (seq, resume.as_mut()) {
                    r.seq = r.seq.max(seq);
                }
                match event {
                    EventV1::Ready { ref session_id, .. } => {
                        *attempt = 0;
                        *resume = session_id.clone().map(|id| Resume { session_id: id, seq: seq.unwrap_or(0) });
                    }
                    EventV1::Resumed => {
                        *attempt = 0;
                        let _ = ev_tx.send(GatewayEvent::Resumed);
                        continue;
                    }
                    EventV1::InvalidSession { resumable } => {
                        if !resumable {
                            *resume = None;
                        }
                        return End::Dropped("session expired".into());
                    }
                    EventV1::Logout => return End::LoggedOut,
                    // the token is not (or no longer) valid: signed out,
                    // like the web; reconnecting would only be refused again
                    ref e if refuses_session(e) => {
                        let _ = deliver(ev_tx, event);
                        return End::LoggedOut;
                    }
                    EventV1::Pong { .. } | EventV1::Authenticated => continue,
                    _ => {}
                }
                if !deliver(ev_tx, event) {
                    return End::Stop;
                }
            }
            msg = out_rx.recv() => {
                match msg {
                    None | Some(Outgoing::Stop) => {
                        let _ = sink.send(WsMessage::Close(None)).await;
                        return End::Stop;
                    }
                    Some(Outgoing::Message(m)) => {
                        let text = serde_json::to_string(&m).unwrap_or_default();
                        if let Err(e) = sink.send(WsMessage::text(text)).await {
                            return End::Dropped(e.to_string());
                        }
                    }
                }
            }
            _ = ping.tick() => {
                if last_seen.elapsed() > Duration::from_secs(75) {
                    return End::Dropped("no answer from server".into());
                }
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_millis() as usize)
                    .unwrap_or(0);
                let ping = ClientMessage::Ping { data: Ping::Number(now), responded: None };
                if let Err(e) = sink.send(WsMessage::text(serde_json::to_string(&ping).unwrap_or_default())).await {
                    return End::Dropped(e.to_string());
                }
            }
        }
    }
}

/// `Error { InvalidSession }`: the server refused the token on Authenticate
fn refuses_session(event: &EventV1) -> bool {
    match event {
        EventV1::Error { data } => serde_json::to_value(data)
            .ok()
            .and_then(|v| {
                v.get("type")
                    .and_then(|t| t.as_str())
                    .map(|t| t == "InvalidSession")
            })
            .unwrap_or(false),
        _ => false,
    }
}

/// Sends an event on, unpacking `Bulk`. False when nobody listens any more.
fn deliver(tx: &mpsc::UnboundedSender<GatewayEvent>, event: EventV1) -> bool {
    match event {
        EventV1::Bulk { v } => v.into_iter().all(|e| deliver(tx, e)),
        e => tx.send(GatewayEvent::Event(Box::new(e))).is_ok(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_grows_and_caps() {
        assert!(backoff(0) >= Duration::from_secs(1) && backoff(0) < Duration::from_secs(2));
        assert!(backoff(3) >= Duration::from_secs(8));
        assert!(backoff(20) < Duration::from_secs(31));
    }

    #[test]
    fn socket_base_has_a_path() {
        assert_eq!(socket_base("ws://127.0.0.1:54703"), "ws://127.0.0.1:54703/");
        assert_eq!(
            socket_base("wss://ws.zrzur.com/events"),
            "wss://ws.zrzur.com/events"
        );
    }

    #[test]
    fn ready_query() {
        let q = ReadyFields::app().query();
        assert!(q.starts_with("&ready=users"));
        assert!(q.contains("&ready=channel_unreads"));
        assert_eq!(ReadyFields::default().query(), "");
    }

    #[test]
    fn invalid_session_error_signs_out() {
        let (ev, _) = parse_frame(r#"{"type":"Error","data":{"type":"InvalidSession"}}"#).unwrap();
        assert!(refuses_session(&ev));
        let (other, _) =
            parse_frame(r#"{"type":"Error","data":{"type":"InternalError"}}"#).unwrap();
        assert!(!refuses_session(&other));
        assert!(!refuses_session(&EventV1::Authenticated));
    }

    #[test]
    fn bulk_is_unpacked() {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let bulk = EventV1::Bulk {
            v: vec![EventV1::Authenticated, EventV1::Logout],
        };
        assert!(deliver(&tx, bulk));
        assert!(matches!(
            *match rx.try_recv().unwrap() {
                GatewayEvent::Event(e) => e,
                _ => panic!(),
            },
            EventV1::Authenticated
        ));
        assert!(rx.try_recv().is_ok());
    }

    #[test]
    fn ready_query_carries_intents() {
        assert_eq!(ReadyFields::server_default().query(), "");
        assert_eq!(
            ReadyFields::only(["users"]).with_intents(1027).query(),
            "&ready=users&intents=1027"
        );
        assert_eq!(Intents::MESSAGE_CONTENT, 1 << 10);
    }
}

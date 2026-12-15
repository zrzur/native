//! Prints every event the session receives, one line each: what a bot or a
//! client can react to.
//!
//! ```text
//! ZRZUR_TOKEN=<token> cargo run -p zrzur-core --example watch_events
//! ```
//! A bot that should see message text: `ZRZUR_INTENTS=1087` (default intents + MESSAGE_CONTENT).

use zrzur_core::prelude::*;

fn main() -> zrzur_core::Result<()> {
    block_on(async {
        let client = Client::from_env()?;
        // events() opens the socket without waiting for Ready: we see it all
        let mut events = client.events()?;
        while let Some(event) = events.next().await {
            match &event {
                CoreEvent::Config(c) => println!("config: server {}", c.version()),
                CoreEvent::Gateway(GatewayEvent::Connecting(n)) => println!("connecting (attempt {n})"),
                CoreEvent::Gateway(GatewayEvent::Disconnected { reason, retry_in }) => {
                    println!("disconnected: {reason}; again in {retry_in:?}")
                }
                CoreEvent::Gateway(GatewayEvent::Resumed) => println!("resumed"),
                CoreEvent::Gateway(GatewayEvent::LoggedOut) => {
                    println!("logged out");
                    break;
                }
                CoreEvent::Gateway(GatewayEvent::Event(e)) => match e.as_ref() {
                    EventV1::Ready { .. } => println!(
                        "ready: {} servers, {} channels, {} users",
                        client.with_store(|s| s.servers.len()),
                        client.with_store(|s| s.channels.len()),
                        client.with_store(|s| s.users.len()),
                    ),
                    EventV1::Message(m) => println!(
                        "message in {} from {}: {}",
                        m.channel,
                        client.display_name(&m.author, None),
                        m.content.as_deref().unwrap_or("")
                    ),
                    other => println!("event: {}", event_name(other)),
                },
                CoreEvent::StartFailed(e) => {
                    eprintln!("could not start: {e:?}");
                    break;
                }
                CoreEvent::Error(e) => eprintln!("error: {e:?}"),
                _ => println!("core: {}", core_name(&event)),
            }
        }
        Ok(())
    })
}

/// The event's `type` as the server names it (`ChannelStartTyping` …).
fn event_name(e: &EventV1) -> String {
    serde_json::to_value(e)
        .ok()
        .and_then(|v| v.get("type").and_then(|t| t.as_str()).map(str::to_owned))
        .unwrap_or_else(|| "?".into())
}

fn core_name(e: &CoreEvent) -> &'static str {
    match e {
        CoreEvent::Outbox { .. } => "outbox changed",
        CoreEvent::Sent(_) => "message sent",
        CoreEvent::Page { .. } => "page of messages",
        CoreEvent::PageFailed { .. } => "page failed",
        CoreEvent::User(_) => "user changed",
        CoreEvent::DmOpened(_) => "DM opened",
        CoreEvent::Members(_) => "members",
        _ => "other",
    }
}

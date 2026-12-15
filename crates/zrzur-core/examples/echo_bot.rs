//! A bot that answers "!ping" with "Pong!" (and echoes "!echo <text>").
//!
//! ```text
//! ZRZUR_BOT=1 ZRZUR_TOKEN=<bot token> cargo run -p zrzur-core --example echo_bot
//! ```
//! Invite the bot to a server first (developer portal → your bot → invite).

use zrzur_core::prelude::*;

fn main() -> zrzur_core::Result<()> {
    block_on(async {
        let client = Client::from_env()?;
        let mut events = client.connect().await?;
        let me = client.my_id().unwrap_or_default();
        println!("listening in {} servers; Ctrl+C to stop", client.servers().len());

        while let Some(message) = events.next_message().await {
            if message.author == me {
                continue; // never answer ourselves
            }
            let text = message.content.as_deref().unwrap_or("").trim();
            let answer = if text == "!ping" {
                Some("Pong!".to_owned())
            } else {
                text.strip_prefix("!echo ").map(str::to_owned)
            };
            if let Some(answer) = answer {
                match client.reply(&message, &answer, false).await {
                    Ok(sent) => println!("answered {} in {}", message.id, sent.channel),
                    Err(e) => eprintln!("could not answer: {e}"),
                }
            }
        }
        Ok(())
    })
}

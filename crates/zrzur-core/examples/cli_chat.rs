//! A chat in the terminal: shows the last messages of a channel, prints new
//! ones as they come, and sends every line you type.
//!
//! ```text
//! ZRZUR_TOKEN=<token> cargo run -p zrzur-core --example cli_chat -- <channel id>
//! ```
//! A bot that should see message text: `ZRZUR_INTENTS=1087` (default intents + MESSAGE_CONTENT).
//! Without a channel id it lists the channels you can pick from.

use zrzur_core::prelude::*;

fn main() -> zrzur_core::Result<()> {
    block_on(async {
        let client = Client::from_env()?;
        let mut events = client.connect().await?;

        let Some(channel) = std::env::args().nth(1) else {
            println!("usage: cli_chat <channel id>; your channels:");
            for server in client.servers() {
                for c in client.channels_of(&server.id) {
                    if let v0::Channel::TextChannel { id, name, .. } = &c {
                        println!("  {id}  {} / #{name}", server.name);
                    }
                }
            }
            return Ok(());
        };

        for m in client.messages(&channel, 20).await? {
            print_message(&client, &m);
        }

        // stdin is blocking: read it on a thread, hand lines over a channel
        let (tx, mut lines) = tokio::sync::mpsc::unbounded_channel::<String>();
        std::thread::spawn(move || {
            for line in std::io::stdin().lines().map_while(Result::ok) {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });

        loop {
            tokio::select! {
                line = lines.recv() => {
                    let Some(line) = line else { break }; // stdin closed
                    if line.trim().is_empty() { continue }
                    if let Err(e) = client.send(&channel, &line).await {
                        eprintln!("! not sent: {e}");
                    }
                }
                message = events.next_message() => {
                    let Some(m) = message else { break };
                    if m.channel == channel {
                        print_message(&client, &m);
                    }
                }
            }
        }
        client.stop();
        Ok(())
    })
}

fn print_message(client: &Client, m: &v0::Message) {
    let name = client.display_name(&m.author, None);
    let files = m.attachments.as_ref().map(|a| a.len()).unwrap_or(0);
    let extra = if files > 0 { format!(" [{files} file(s)]") } else { String::new() };
    println!("<{name}> {}{extra}", m.content.as_deref().unwrap_or(""));
}

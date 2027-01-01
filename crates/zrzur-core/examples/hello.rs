//! Sign in and print your servers and their channels.
//!
//! ```text
//! ZRZUR_TOKEN=<token> cargo run -p zrzur-core --example hello
//! ZRZUR_BOT=1 ZRZUR_TOKEN=<bot token> cargo run -p zrzur-core --example hello
//! ```
//! `ZRZUR_API` picks the server (default: Zrzur's own, https://api.zrzur.com; the local stack is http://127.0.0.1:54702).

use zrzur_core::prelude::*;

fn main() -> zrzur_core::Result<()> {
    block_on(async {
        let client = Client::from_env()?;
        let me = client.me().await?;
        println!(
            "signed in as {} ({})",
            me.username,
            if me.bot.is_some() { "bot" } else { "user" }
        );

        client.connect().await?; // waits for Ready: the state is filled
        let servers = client.servers();
        println!("{} servers", servers.len());
        for server in servers {
            println!("- {} [{}]", server.name, server.id);
            for channel in client.channels_of(&server.id) {
                println!("    # {} [{}]", channel_name(&channel), channel.id());
            }
        }
        client.stop();
        Ok(())
    })
}

fn channel_name(channel: &v0::Channel) -> String {
    match channel {
        v0::Channel::TextChannel { name, .. } | v0::Channel::Group { name, .. } => name.clone(),
        other => other.id().to_owned(),
    }
}

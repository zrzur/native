//! Uploads a file and sends it to a channel.
//!
//! ```text
//! ZRZUR_TOKEN=<token> cargo run -p zrzur-core --example upload_file -- <channel id> <path> [text]
//! ```

use std::path::PathBuf;

use zrzur_core::prelude::*;

fn main() -> zrzur_core::Result<()> {
    let mut args = std::env::args().skip(1);
    let (Some(channel), Some(path)) = (args.next(), args.next()) else {
        eprintln!("usage: upload_file <channel id> <path> [text]");
        std::process::exit(2);
    };
    let text = args.collect::<Vec<_>>().join(" ");
    block_on(async {
        let client = Client::from_env()?;
        let (max_size, _) = zrzur_core::session::attachment_limits(Some(&client.config().await?));
        let size = std::fs::metadata(&path)?.len();
        if size > max_size {
            eprintln!("{path} is {size} bytes; this server takes at most {max_size}");
            std::process::exit(1);
        }
        let message = client
            .send_file(&channel, &PathBuf::from(&path), &text)
            .await?;
        let files = message.attachments.unwrap_or_default();
        for f in files {
            println!(
                "sent {} ({} bytes) as {} in message {}",
                f.filename, f.size, f.id, message.id
            );
        }
        Ok(())
    })
}

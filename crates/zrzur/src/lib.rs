//! **Build on Zrzur.** One crate for new apps, bots, tools and clients:
//! the client core, plus the other parts behind features.
//!
//! | feature    | crate            | what it gives                                     |
//! |------------|------------------|---------------------------------------------------|
//! | (always)   | `zrzur-core`     | [`Client`], REST, events socket, state, sessions  |
//! | (always)   | `zrzur-types`    | the server's wire types ([`models`], [`EventV1`]) |
//! | (always)   | `zrzur-logic`    | the web client's rules (no UI)                    |
//! | `voice`    | `zrzur-voice`    | voice calls (LiveKit, devices, noise filters)     |
//! | `cache`    | `zrzur-cache`    | the encrypted local cache (SQLite)                |
//! | `media`    | `zrzur-media`    | audio/video player engine                         |
//! | `i18n`     | `zrzur-i18n`     | the seven languages, the web's catalogues         |
//! | `markdown` | `zrzur-markdown` | message Markdown → render tree                    |
//! | `bidi`     | `zrzur-bidi`     | right-to-left text layout                         |
//! | `text`     | i18n + markdown + bidi                                               ||
//! | `full`     | everything                                                           ||
//!
//! No feature depends on GPUI (or any UI toolkit): draw with what you like.
//!
//! ```no_run
//! use zrzur::prelude::*;
//!
//! fn main() -> zrzur::Result<()> {
//!     zrzur::block_on(async {
//!         let client = Client::from_env()?; // ZRZUR_API, ZRZUR_TOKEN, ZRZUR_BOT=1 for bots
//!         let mut events = client.connect().await?;
//!         while let Some(m) = events.next_message().await {
//!             if m.content.as_deref() == Some("!ping") {
//!                 client.reply(&m, "Pong!", false).await?;
//!             }
//!         }
//!         Ok(())
//!     })
//! }
//! ```
//!
//! Guide: `docs/BUILD-ON-CORE.md` in the native repository.

pub use zrzur_core as core;
pub use zrzur_core::{
    Api, ApiError, AppCore, Client, ClientBuilder, CoreEvent, Error, Event, Events, Result, Store, Token, block_on,
    models, runtime,
};
pub use zrzur_logic as logic;
pub use zrzur_types as types;
pub use zrzur_types::EventV1;

#[cfg(feature = "bidi")]
pub use zrzur_bidi as bidi;
#[cfg(feature = "cache")]
pub use zrzur_cache as cache;
#[cfg(feature = "i18n")]
pub use zrzur_i18n as i18n;
#[cfg(feature = "markdown")]
pub use zrzur_markdown as markdown;
#[cfg(feature = "media")]
pub use zrzur_media as media;
#[cfg(feature = "voice")]
pub use zrzur_voice as voice;

/// `use zrzur::prelude::*;`: the core's prelude (same names).
pub mod prelude {
    pub use zrzur_core::prelude::*;
}

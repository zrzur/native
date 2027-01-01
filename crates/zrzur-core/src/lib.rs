//! The Zrzur client core: everything except drawing. Build bots, tools,
//! services and other clients on it; the desktop app (GPUI) and the phone
//! apps (UniFFI, `zrzur-ffi`) sit on the same code.
//!
//! # Quick start
//!
//! ```no_run
//! use zrzur_core::prelude::*;
//!
//! fn main() -> zrzur_core::Result<()> {
//!     zrzur_core::block_on(async {
//!         // ZRZUR_API (default: the local stack) and ZRZUR_TOKEN; ZRZUR_BOT=1 for a bot token
//!         let client = Client::from_env()?;
//!         let mut events = client.connect().await?; // socket open, Ready applied
//!         for server in client.servers() {
//!             println!("{} ({} channels)", server.name, server.channels.len());
//!         }
//!         while let Some(message) = events.next_message().await {
//!             if message.content.as_deref() == Some("!ping") {
//!                 client.reply(&message, "Pong!", false).await?;
//!             }
//!         }
//!         Ok(())
//!     })
//! }
//! ```
//!
//! Or build it yourself:
//!
//! ```no_run
//! # use zrzur_core::prelude::*;
//! # fn f() -> zrzur_core::Result<()> {
//! let client = Client::builder()
//!     .api("http://127.0.0.1:54702")
//!     .bot_token(std::env::var("ZRZUR_TOKEN").unwrap_or_default())
//!     .build()?;
//! # Ok(()) }
//! ```
//!
//! # The parts
//!
//! - [`Client`] / [`ClientBuilder`] (module [`client`]): the entry point.
//!   Typed [`Error`], events as a stream ([`Events`]), one runtime
//!   ([`runtime()`], [`block_on`]).
//! - [`session::AppCore`]: the session under the `Client` (outbox with
//!   retries, uploads, accounts, the socket); what the desktop app uses.
//! - [`api`] / [`routes`] / [`routes_core`]: the REST API, typed with the
//!   server's own models ([`models`]).
//! - [`gateway`]: the events socket, with resume and reconnect.
//! - [`store`]: the state built from `Ready` and events; [`patch`] applies
//!   partial updates the way the server defines them.
//! - [`platform`]: the traits an app implements (paths, secret store,
//!   notifications, idle time, file reading); plain ones for tools.
//! - [`permissions`], [`links`] (`zrzur://` links), [`notify`] (whether to
//!   notify), [`stores`] (synced settings), [`errors`] (error → message key).
//!
//! Voice, the local cache, media, translations, Markdown and right-to-left
//! text are separate crates (`zrzur-voice`, `zrzur-cache`, `zrzur-media`,
//! `zrzur-i18n`, `zrzur-markdown`, `zrzur-bidi`); the `zrzur` crate puts
//! them behind features. No core crate depends on GPUI.
//! Guide: `docs/BUILD-ON-CORE.md`.

pub mod accounts;
pub mod api;
pub mod client;
pub mod gateway;
pub mod notify;
pub mod outbox;
pub mod patch;
pub mod permissions;
pub mod platform;
// lane select: spell checking behind one trait, per-OS engines in the apps
pub mod errors;
pub mod links;
pub mod net_policy;
pub mod platform_spell;
pub mod routes;
pub mod routes_pagesx;
pub mod routes_setx;
// a self-hosted server's address, as typed on the sign-in screen (0087)
pub mod own_server;
pub mod revoke;
// (lane e2ee) messages leave through the encryption codec when one is set
pub mod codec;
// (security M1) chats known to be encrypted: no plain send or call there
pub mod known_encrypted;
pub mod routes_core;
pub mod routes_gaps;
pub mod routes_privacy;
pub mod routes_room_apps;
pub mod routes_routes;
pub mod routes_studio;
// (lane dmove) Move your server from Discord (proposal 0047)
pub mod routes_dmove;
// lane passkey: passkey sign-in and the account's passkeys
pub mod routes_passkey;
// lane infra: screen calls by what they do (`Op`), side-service clients
pub mod routes_ui;
pub mod runtime;
pub mod session;
pub mod store;
pub mod stores;

pub use api::{Api, ApiError};
pub use client::{Client, ClientBuilder, Error, Event, Events, Result, Token};
pub use routes::InstanceConfig;
pub use runtime::{block_on, runtime};
pub use session::{AppCore, CoreEvent};
pub use store::{Changes, Store};
pub use zrzur_types as types;
/// A bot embed's live progress bar (proposal 0050)
pub use zrzur_types::embed_progress;
pub use zrzur_types::models;
/// Role name styles (proposal 0052)
pub use zrzur_types::role_name_style;
pub use zrzur_types::room_activity;
/// Activities of bots (proposal 0067)
pub use zrzur_types::room_app;
pub use zrzur_types::thread_extra;

/// The names most programs need: `use zrzur_core::prelude::*;`.
pub mod prelude {
    pub use crate::api::{Api, ApiError};
    pub use crate::client::{Client, ClientBuilder, Error, Event, Events, Token};
    pub use crate::gateway::{GatewayEvent, Intents, ReadyFields};
    pub use crate::models as v0;
    pub use crate::platform::Platform;
    pub use crate::runtime::block_on;
    pub use crate::session::{AppCore, CoreEvent};
    pub use crate::store::Store;
    pub use crate::types::EventV1;
    pub use futures_util::StreamExt as _;
}

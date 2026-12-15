//! The Zrzur client core: everything except drawing.
//!
//! - [`api`] / [`routes`]: the REST API, typed with the server's own models
//! - [`gateway`]: the events socket, with resume and reconnect
//! - [`store`]: the state built from Ready and events
//! - [`patch`]: applying partial updates the way the server defines them
//!
//! The desktop app (GPUI), and later mobile (UniFFI) and web (WASM), sit on
//! top of this crate. See `docs/proposals/0042-desktop-in-rust-plan.md`.

pub mod accounts;
pub mod api;
pub mod gateway;
pub mod notify;
pub mod outbox;
pub mod patch;
pub mod permissions;
pub mod platform;
// lane select: spell checking behind one trait, per-OS engines in the apps
pub mod platform_spell;
pub mod routes;
pub mod routes_setx;
pub mod routes_pagesx;
pub mod errors;
pub mod links;
pub mod routes_core;
pub mod routes_routes;
pub mod routes_privacy;
pub mod runtime;
pub mod session;
pub mod store;
pub mod stores;

pub use api::{Api, ApiError};
pub use runtime::runtime;
pub use routes::InstanceConfig;
pub use store::{Changes, Store};
pub use zrzur_types as types;
pub use zrzur_types::models;

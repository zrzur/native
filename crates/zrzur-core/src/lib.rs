//! The Zrzur client core: everything except drawing.
//!
//! - [`api`] / [`routes`]: the REST API, typed with the server's own models
//! - [`gateway`]: the events socket, with resume and reconnect
//! - [`store`]: the state built from Ready and events
//! - [`patch`]: applying partial updates the way the server defines them
//!
//! The desktop app (GPUI), and later mobile (UniFFI) and web (WASM), sit on
//! top of this crate. See `docs/proposals/0042-desktop-in-rust-plan.md`.

pub mod api;
pub mod gateway;
pub mod outbox;
pub mod patch;
pub mod permissions;
pub mod routes;
pub mod routes_setx;
pub mod routes_pagesx;
pub mod routes_routes;
pub mod runtime;
pub mod store;

pub use api::{Api, ApiError};
pub use runtime::runtime;
pub use routes::InstanceConfig;
pub use store::{Changes, Store};
pub use zrzur_types as types;
pub use zrzur_types::models;

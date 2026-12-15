//! The web client's non-visual logic, ported 1:1 to Rust (no GPUI here).
//!
//! Each module names the web file it ports (`packages/client/...`). The
//! desktop app wires these into its views; see `apps/desktop/src/logic/`.
//!
//! - [`state`]: the persisted stores (`components/state/**`) and sync
//! - [`client`]: `components/client/**` rules (not `e2ee/`, not the workers)
//! - [`keybinds`]: `components/keybinds/**` (keymap, labels, actions)
//! - [`common`]: `components/common/lib/*` helpers
//! - [`text`]: chat-view logic (`src/interface/channels/text/*`,
//!   `components/app/interface/channels/**`, saved, scheduled)
//! - [`nav`]: navigation logic (`src/interface/navigation/**`)

pub mod client;
pub mod common;
pub mod keybinds;
pub mod nav;
pub mod state;
pub mod text;

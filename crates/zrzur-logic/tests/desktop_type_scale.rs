//! (lane kit, review item 14) The desktop app's type-scale check
//! (`crates/zrzur-ui-kit/src/type_scale.rs`, the web's typeScale.test.ts)
//! run from this small crate, so `cargo test -p zrzur-logic` runs it
//! without building the whole desktop app.
#[path = "../../../crates/zrzur-ui-kit/src/type_scale.rs"]
#[allow(dead_code)]
mod type_scale;

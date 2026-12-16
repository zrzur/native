//! (K38 split) The settings area, moving out of the app crate one piece at
//! a time. First the pieces every settings page (and a few other screens)
//! draw with and that need nothing from the app: the setting rows and
//! sections ([`parts`], the web's `settings/*` building blocks), the paged
//! table ([`data_table`]), the unsaved-changes guard ([`leave_guard`]) and
//! the Appearance preview ([`appearance_preview`]). The pages themselves
//! still live in `apps/desktop/src/ui/settings` (they read the app state);
//! `native-test/release/split-plan.md` (workspace notes) has the plan for them.
//! The app re-exports these modules as `crate::ui::settings::{parts, …}`.

pub mod appearance_preview;
pub mod data_table;
pub mod leave_guard;
pub mod parts;

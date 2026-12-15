//! `components/state/stores/Tabs.ts`: saved in-app tabs (P7-19), on this
//! device only (never synced). Empty (`null`) until the user turns tabs on
//! in Settings, and emptied again when they turn them off.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::store::{StoreKind, to_value};
use super::tabs_logic::{TabsState, clean_tabs};

/// `TypeTabs`
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tabs {
    /// `null` when tabs are off
    pub saved: Option<TabsState>,
}

impl StoreKind for Tabs {
    const KEY: &'static str = "tabs";

    fn default_value() -> Self {
        Self { saved: None }
    }

    fn clean(input: &Value) -> Self {
        Self {
            saved: input.get("saved").and_then(clean_tabs),
        }
    }
}

impl Tabs {
    /// `get saved`: tabs saved on this device, if any.
    pub fn saved(&self) -> Option<&TabsState> {
        self.saved.as_ref()
    }

    /// `save`: save tabs (cleaned), or forget them with `None`.
    pub fn save(&mut self, value: Option<&TabsState>) {
        self.saved = value.and_then(|v| clean_tabs(&to_value(v)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::tabs_logic::create_tabs;
    use serde_json::json;

    #[test]
    fn default_is_null_and_junk_cleans_to_null() {
        assert_eq!(to_value(&Tabs::default_value()), json!({"saved": null}));
        assert_eq!(
            Tabs::clean(&json!({"saved": {"tabs": []}})),
            Tabs::default_value()
        );
        assert_eq!(Tabs::clean(&json!("junk")), Tabs::default_value());
    }

    #[test]
    fn save_cleans_and_forgets() {
        let mut store = Tabs::default_value();
        let state = create_tabs("/app", "a");
        store.save(Some(&state));
        assert_eq!(store.saved(), Some(&state));
        assert_eq!(Tabs::clean(&to_value(&store)), store);
        store.save(None);
        assert_eq!(store.saved(), None);
    }
}

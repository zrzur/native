//! `components/state/stores/Experiments.ts` (store "experiments").
//!
//! No experiment is available now (`AVAILABLE_EXPERIMENTS` is empty): the
//! names stay so old saved settings still parse. The web's placeholder
//! titles (`EXPERIMENTS`) are not shown anywhere and are not ported.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::store::StoreKind;

/// `Experiment`: every known name.
pub const EXPERIMENT_NAMES: &[&str] = &["gif_picker", "plugins"];
/// `AVAILABLE_EXPERIMENTS`.
pub const AVAILABLE_EXPERIMENTS: &[&str] = &[];
/// `DEFAULT_EXPERIMENTS`.
pub const DEFAULT_EXPERIMENTS: &[&str] = &[];
/// `ALWAYS_ON_DEVELOPMENT_EXPERIMENTS`.
pub const ALWAYS_ON_DEVELOPMENT_EXPERIMENTS: &[&str] = &[];

/// `TypeExperiments`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Experiments {
    pub enabled: Vec<String>,
    pub safe_mode: bool,
}

impl StoreKind for Experiments {
    const KEY: &'static str = "experiments";

    fn default_value() -> Self {
        Self {
            enabled: DEFAULT_EXPERIMENTS
                .iter()
                .map(|s| (*s).to_owned())
                .collect(),
            safe_mode: false,
        }
    }

    /// Only available experiments, once each; safe mode never survives.
    fn clean(input: &Value) -> Self {
        let mut enabled: Vec<String> = Vec::new();
        for e in input
            .get("enabled")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            if AVAILABLE_EXPERIMENTS.contains(&e) && !enabled.iter().any(|x| x == e) {
                enabled.push(e.to_owned());
            }
        }
        Self {
            enabled,
            safe_mode: false,
        }
    }
}

impl Experiments {
    /// `isEnabled(experiment)`; `dev` is `import.meta.env.DEV`.
    pub fn is_enabled(&self, experiment: &str, dev: bool) -> bool {
        !self.safe_mode
            && ((dev && ALWAYS_ON_DEVELOPMENT_EXPERIMENTS.contains(&experiment))
                || self.enabled.iter().any(|e| e == experiment))
    }

    /// `enable(experiment)`.
    pub fn enable(&mut self, experiment: &str, dev: bool) {
        if !self.is_enabled(experiment, dev) {
            self.enabled.push(experiment.to_owned());
        }
    }

    /// `disable(experiment)`.
    pub fn disable(&mut self, experiment: &str, dev: bool) {
        if self.is_enabled(experiment, dev) {
            self.enabled.retain(|e| e != experiment);
        }
    }

    /// `setEnabled(key, enabled)`.
    pub fn set_enabled(&mut self, key: &str, enabled: bool, dev: bool) {
        if enabled {
            self.enable(key, dev)
        } else {
            self.disable(key, dev)
        }
    }

    /// `toggleSafeMode()`.
    pub fn toggle_safe_mode(&mut self) {
        self.safe_mode = !self.safe_mode;
    }

    /// `reset()`.
    pub fn reset(&mut self) {
        self.enabled.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn nothing_available_and_safe_mode_resets() {
        let e =
            Experiments::clean(&json!({"enabled": ["gif_picker", "plugins"], "safeMode": true}));
        assert_eq!(e, Experiments::default_value());
        let mut e = e;
        e.enable("plugins", false);
        assert!(e.is_enabled("plugins", false));
        e.toggle_safe_mode();
        assert!(!e.is_enabled("plugins", false));
        e.toggle_safe_mode();
        e.set_enabled("plugins", false, false);
        assert!(e.enabled.is_empty());
    }
}

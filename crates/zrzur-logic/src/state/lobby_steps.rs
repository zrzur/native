//! `components/state/stores/LobbySteps.ts` (synced store "lobby-steps"):
//! the lobby's "Start here" steps a member has done, per server.
//!
//! Note: past [`SERVER_LIMIT`] the web drops the oldest added; here the
//! map is sorted by server id (ULIDs, so oldest servers first).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::store::StoreKind;
use crate::common::js::utf16_len;

/// `STEPS`.
pub const STEPS: [&str; 4] = ["rules", "hello", "voice", "profile"];

/// Most servers remembered.
pub const SERVER_LIMIT: usize = 200;

/// `TypeLobbySteps`: steps done, by server id.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct LobbySteps(pub BTreeMap<String, Vec<String>>);

impl StoreKind for LobbySteps {
    const KEY: &'static str = "lobby-steps";

    fn default_value() -> Self {
        Self::default()
    }

    fn clean(input: &Value) -> Self {
        let mut out = BTreeMap::new();
        let Some(m) = input.as_object() else {
            return Self(out);
        };
        for (server, steps) in m.iter().skip(m.len().saturating_sub(SERVER_LIMIT)) {
            if utf16_len(server) > 64 {
                continue;
            }
            let mut kept: Vec<String> = Vec::new();
            for step in steps
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
            {
                if STEPS.contains(&step) && !kept.iter().any(|k| k == step) {
                    kept.push(step.to_owned());
                }
            }
            if !kept.is_empty() {
                out.insert(server.clone(), kept);
            }
        }
        Self(out)
    }
}

impl LobbySteps {
    /// `done(serverId)`.
    pub fn done(&self, server_id: &str) -> &[String] {
        self.0.get(server_id).map(Vec::as_slice).unwrap_or(&[])
    }

    /// `mark(serverId, step)`: once; it stays done. Returns whether it changed.
    pub fn mark(&mut self, server_id: &str, step: &str) -> bool {
        if self.done(server_id).iter().any(|s| s == step) {
            return false;
        }
        self.0
            .entry(server_id.to_owned())
            .or_default()
            .push(step.to_owned());
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // LobbySteps.test.ts
    #[test]
    fn keeps_known_steps_once_per_server() {
        let s = LobbySteps::clean(
            &json!({"s1": ["rules", "rules", "hello", "nope"], "s2": [], "s3": "bad"}),
        );
        assert_eq!(
            serde_json::to_value(&s).unwrap(),
            json!({"s1": ["rules", "hello"]})
        );
    }

    #[test]
    fn starts_empty() {
        assert_eq!(
            serde_json::to_value(LobbySteps::default_value()).unwrap(),
            json!({})
        );
    }

    #[test]
    fn mark_once() {
        let mut s = LobbySteps::default();
        assert!(s.mark("a", "voice"));
        assert!(!s.mark("a", "voice"));
        assert_eq!(s.done("a"), ["voice".to_owned()]);
    }
}

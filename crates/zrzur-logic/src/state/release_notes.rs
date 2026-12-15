//! `components/state/stores/ReleaseNotes.ts` (synced store "release-notes").

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::store::{StoreKind, read};

/// `TypeReleaseNotes`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseNotes {
    /// Id of the last seen changelog.
    pub last_seen_id: String,
    /// Timestamp of the last seen changelog (unused for now).
    pub last_seen_at: String,
}

impl StoreKind for ReleaseNotes {
    const KEY: &'static str = "release-notes";

    fn default_value() -> Self {
        Self::default()
    }

    fn clean(input: &Value) -> Self {
        Self {
            last_seen_id: read::str_or(input, "lastSeenId", ""),
            last_seen_at: read::str_or(input, "lastSeenAt", ""),
        }
    }
}

impl ReleaseNotes {
    /// `markSeen(id, publishedAt)`.
    pub fn mark_seen(&mut self, id: &str, published_at: &str) {
        self.last_seen_id = id.to_owned();
        self.last_seen_at = published_at.to_owned();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn clean_and_mark() {
        let mut r = ReleaseNotes::clean(&json!({"lastSeenId": 4}));
        assert_eq!(r, ReleaseNotes::default());
        r.mark_seen("26.5", "2026-12-12");
        assert_eq!(
            serde_json::to_value(&r).unwrap(),
            json!({"lastSeenId": "26.5", "lastSeenAt": "2026-12-12"})
        );
    }
}

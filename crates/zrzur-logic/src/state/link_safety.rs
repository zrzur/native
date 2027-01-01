//! `components/state/stores/LinkSafety.ts` (store "linkSafety"): origins the
//! person allowed to open without the link warning.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::store::{StoreKind, read};

/// `new URL(url).origin` (WHATWG URL rules, the `url` crate): `"null"`
/// for an opaque origin or an unparsable URL.
pub fn url_origin(url: &str) -> String {
    url::Url::parse(url)
        .map(|u| u.origin().ascii_serialization())
        .unwrap_or_else(|_| "null".into())
}

/// `TypeLinkSafety`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkSafety {
    pub saved_origins: Vec<String>,
}

impl StoreKind for LinkSafety {
    const KEY: &'static str = "linkSafety";

    fn default_value() -> Self {
        Self::default()
    }

    fn clean(input: &Value) -> Self {
        Self {
            saved_origins: read::str_list(input, "savedOrigins"),
        }
    }
}

impl LinkSafety {
    /// `isTrusted(url)`.
    pub fn is_trusted(&self, url: &str) -> bool {
        let origin = url_origin(url);
        origin != "null" && self.saved_origins.contains(&origin)
    }

    /// `trust(url)`: returns whether an origin was added (the web appends
    /// even when it is already there; so does this).
    pub fn trust(&mut self, url: &str) -> bool {
        let origin = url_origin(url);
        if origin == "null" {
            return false;
        }
        self.saved_origins.push(origin);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn origins() {
        assert_eq!(
            url_origin("https://Example.COM/a?b#c"),
            "https://example.com"
        );
        assert_eq!(
            url_origin("https://u:p@example.com:443/"),
            "https://example.com"
        );
        assert_eq!(
            url_origin("http://example.com:8080"),
            "http://example.com:8080"
        );
        assert_eq!(url_origin("http://[::1]:3000/x"), "http://[::1]:3000");
        assert_eq!(url_origin("mailto:a@b.c"), "null");
        assert_eq!(url_origin("javascript://x"), "null");
    }

    #[test]
    fn trust_and_clean() {
        let mut s = LinkSafety::clean(&json!({"savedOrigins": ["https://a.com", 3]}));
        assert_eq!(s.saved_origins, vec!["https://a.com"]);
        assert!(s.is_trusted("https://a.com/path"));
        assert!(!s.is_trusted("https://b.com/"));
        assert!(!s.trust("data:text/plain,x"));
        assert!(s.trust("https://b.com/x"));
        assert!(s.is_trusted("https://B.com"));
        assert_eq!(LinkSafety::clean(&json!({})), LinkSafety::default());
    }
}

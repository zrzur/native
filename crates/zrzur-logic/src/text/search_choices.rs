//! Port of `src/interface/channels/text/searchChoices.ts`: where a search
//! looks and how its results are ordered, and filters picked from the sheet
//! written as typed ones.

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use super::search_syntax::{SearchKey, parse_search};
use crate::common::js::{collapse_spaces, is_js_space, js_trim};

/// `SearchScope` (web signal default `"channel"`)
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SearchScope {
    #[default]
    Channel,
    Server,
}

/// `SearchSort`: `DataMessageSearch.sort` (`MessageSort`), web default `"Latest"`
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SearchSort {
    Relevance,
    #[default]
    Latest,
    Oldest,
}

/// `writeFilter`: a filter as it is written in the search field
pub fn write_filter(key: SearchKey, value: &str) -> String {
    if value.chars().any(is_js_space) {
        format!("{}:\"{value}\"", key.as_str())
    } else {
        format!("{}:{value}", key.as_str())
    }
}

/// `addFilter`: the query with one more filter at its end (once only)
pub fn add_filter(query: &str, key: SearchKey, value: &str) -> String {
    let lower = value.to_lowercase();
    if parse_search(query)
        .tokens
        .iter()
        .any(|t| t.key == key && t.value.to_lowercase() == lower)
    {
        return query.to_string();
    }
    js_trim(&format!("{} {}", js_trim(query), write_filter(key, value))).to_string()
}

fn remove_where(
    query: &str,
    wanted: impl Fn(&super::search_syntax::SearchToken) -> bool,
) -> String {
    let mut out = query.to_string();
    // from the end, so the positions of the ones before stay right
    for token in parse_search(query).tokens.iter().rev() {
        if wanted(token) {
            out.replace_range(token.start..token.end, "");
        }
    }
    collapse_spaces(&out)
}

/// `removeFilter`: the query without the filter `key:value`
pub fn remove_filter(query: &str, key: SearchKey, value: &str) -> String {
    let lower = value.to_lowercase();
    remove_where(query, |t| t.key == key && t.value.to_lowercase() == lower)
}

/// `removeKey`: the query without any filter of this kind (a day replaces a day)
pub fn remove_key(query: &str, key: SearchKey) -> String {
    remove_where(query, |t| t.key == key)
}

/// `dayValue`: today (`today`, the local date) or `days_ago` days before,
/// as the search writes a day: 2026-11-09
pub fn day_value(days_ago: i64, today: NaiveDate) -> String {
    let day = today - chrono::Duration::days(days_ago);
    day.format("%Y-%m-%d").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn written_as_read_back() {
        assert_eq!(write_filter(SearchKey::Has, "image"), "has:image");
        let written = write_filter(SearchKey::From, "Lina Omar");
        let t = &parse_search(&written).tokens[0];
        assert_eq!((t.key, t.value.as_str()), (SearchKey::From, "Lina Omar"));
    }

    #[test]
    fn adds_once() {
        let one = add_filter("party", SearchKey::Has, "image");
        assert_eq!(one, "party has:image");
        assert_eq!(add_filter(&one, SearchKey::Has, "IMAGE"), one);
        assert_eq!(add_filter("", SearchKey::From, "omar"), "from:omar");
    }

    #[test]
    fn removes_one() {
        let query = "party has:image from:omar tonight has:link";
        assert_eq!(
            remove_filter(query, SearchKey::Has, "image"),
            "party from:omar tonight has:link"
        );
        assert_eq!(
            remove_filter(query, SearchKey::From, "omar"),
            "party has:image tonight has:link"
        );
        assert_eq!(remove_filter(query, SearchKey::Has, "video"), query);
    }

    #[test]
    fn removes_a_kind() {
        assert_eq!(
            remove_key("a during:2026-11-09 b during:2026-11-10", SearchKey::During),
            "a b"
        );
    }

    #[test]
    fn days() {
        let now = NaiveDate::from_ymd_opt(2026, 11, 18).unwrap();
        assert_eq!(day_value(0, now), "2026-11-18");
        assert_eq!(day_value(1, now), "2026-11-17");
        assert_eq!(day_value(18, now), "2026-10-31");
        assert_eq!(SearchSort::default(), SearchSort::Latest);
        assert_eq!(SearchScope::default(), SearchScope::Channel);
    }
}

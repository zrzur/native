//! Small helpers shared by the `client` ports that read API answers leniently (no web file of its
//! own: these are the JS idioms the web files use inline — `encodeURIComponent`, `typeof x ===
//! "number"`, truthiness, a request description).

use serde_json::{Map, Value};

/// HTTP method of a request the app makes
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Get,
    Post,
    Put,
    Patch,
    Delete,
}

/// A request as the web passes it to `client.api.raw(method, path, body)`; the app does the call
#[derive(Clone, Debug, PartialEq)]
pub struct ApiRequest {
    pub method: Method,
    /// Path with its query, e.g. `/teams/T/requests?status=Pending`
    pub path: String,
    /// JSON body; `None` sends no body (`undefined` in the web)
    pub body: Option<Value>,
}

impl ApiRequest {
    pub fn new(method: Method, path: impl Into<String>, body: Option<Value>) -> Self {
        Self {
            method,
            path: path.into(),
            body,
        }
    }
}

/// JavaScript's `encodeURIComponent`
pub fn enc(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        let keep = byte.is_ascii_alphanumeric()
            || matches!(
                byte,
                b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')'
            );
        if keep {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// JavaScript truthiness of a JSON value
pub fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|n| n != 0.0 && !n.is_nan()),
        Value::String(s) => !s.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

/// `typeof v === "number"` (JSON numbers are always finite)
pub fn num(value: Option<&Value>) -> Option<f64> {
    value.and_then(Value::as_f64)
}

/// `typeof v === "string"`
pub fn str_of(value: Option<&Value>) -> Option<&str> {
    value.and_then(Value::as_str)
}

/// The object, or an empty one (`v && typeof v === "object" ? v : {}`)
pub fn obj(value: Option<&Value>) -> Map<String, Value> {
    match value {
        Some(Value::Object(map)) => map.clone(),
        _ => Map::new(),
    }
}

/// `Array.isArray(v) ? v.filter(typeof string) : []`
pub fn strings(value: Option<&Value>) -> Vec<String> {
    match value {
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(|item| item.as_str().map(str::to_string))
            .collect(),
        _ => Vec::new(),
    }
}

/// A file id, whether the API sent the id or the whole file (`{ _id }`)
pub fn file_id(file: Option<&Value>) -> Option<&str> {
    match file? {
        Value::String(id) => Some(id.as_str()).filter(|id| !id.is_empty()),
        Value::Object(map) => map.get("_id").and_then(Value::as_str),
        _ => None,
    }
}

/// `${mediaUrl}/${file.tag ?? tag}/${enc(id)}` (teams' and servers' `…FileUrl`)
pub fn file_url(media_url: Option<&str>, file: Option<&Value>, tag: &str) -> Option<String> {
    let id = file_id(file)?;
    let media = media_url.filter(|m| !m.is_empty())?;
    let kind = file
        .and_then(|f| f.get("tag"))
        .and_then(Value::as_str)
        .filter(|t| !t.is_empty())
        .unwrap_or(tag);
    Some(format!("{media}/{kind}/{}", enc(id)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn encodes_like_encode_uri_component() {
        assert_eq!(enc("a b/c?d=é!*'()~"), "a%20b%2Fc%3Fd%3D%C3%A9!*'()~");
    }

    #[test]
    fn reads_files() {
        assert_eq!(
            file_url(Some("https://m"), Some(&json!("F")), "icons").as_deref(),
            Some("https://m/icons/F")
        );
        assert_eq!(
            file_url(
                Some("https://m"),
                Some(&json!({ "_id": "F", "tag": "banners" })),
                "icons"
            )
            .as_deref(),
            Some("https://m/banners/F")
        );
        assert_eq!(file_url(None, Some(&json!("F")), "icons"), None);
        assert_eq!(file_url(Some("https://m"), None, "icons"), None);
    }
}

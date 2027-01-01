//! `inventory.ts`: typed access to the Bot API inventory (generated from
//! the backend, its OpenAPI document and the SDKs). The parts are the
//! web's `data/botApi/*.json`, inflated when a page shows them.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock};

use serde_json::{Map, Value};

use super::bundle;

static EMPTY: LazyLock<Value> = LazyLock::new(|| Value::Null);

pub fn part(name: &str) -> Arc<Value> {
    bundle::json(&format!("api/{name}")).unwrap_or_else(|| Arc::new(Value::Null))
}

pub fn arr(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or(&[])
}

pub fn s<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or("")
}

pub fn get<'a>(v: &'a Value, key: &str) -> &'a Value {
    v.get(key).unwrap_or(&EMPTY)
}

/// Every schema of every section (`inventory.schemas`), merged once
static SCHEMAS: LazyLock<HashMap<String, Value>> = LazyLock::new(|| {
    let mut all = HashMap::new();
    for name in bundle::names("api/section-") {
        if let Some(v) = bundle::json(&name)
            && let Some(map) = v.get("schemas").and_then(Value::as_object)
        {
            for (k, s) in map {
                all.insert(k.clone(), s.clone());
            }
        }
    }
    all
});

/// `endpointsFor`
pub fn endpoints_for(section: &str) -> Vec<Value> {
    arr(get(&part(&format!("section-{section}")), "endpoints")).to_vec()
}

/// `endpointSlug`: `post-channels-target-messages`
pub fn endpoint_slug(method: &str, path: &str) -> String {
    let raw = format!("{method}-{path}")
        .to_lowercase()
        .replace(['{', '}', '@'], "");
    let mut out = String::new();
    let mut dash = false;
    for c in raw.chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            if dash && !out.is_empty() {
                out.push('-');
            }
            dash = false;
            out.push(c);
        } else {
            dash = true;
        }
    }
    out
}

pub fn slug_of(e: &Value) -> String {
    endpoint_slug(s(e, "method"), s(e, "path"))
}

/// `pageOfSection`
pub fn page_of_section(section: &str) -> &str {
    match section {
        "getting-started" => "overview",
        "members" => "users",
        other => other,
    }
}

/// `botSdk`: helpers of the bot SDK only
pub fn bot_sdk(e: &Value) -> Vec<&Value> {
    arr(get(e, "sdk"))
        .iter()
        .filter(|f| s(f, "package") == "@zrzur/sdk/bot")
        .collect()
}

fn ref_name(r: &str) -> &str {
    r.rsplit('/').next().unwrap_or(r)
}

/// `resolveSchema`: follow `$ref` and single-entry `allOf`
pub fn resolve_schema(schema: &Value) -> Option<Value> {
    if !schema.is_object() {
        return None;
    }
    if let Some(r) = schema.get("$ref").and_then(Value::as_str) {
        return SCHEMAS.get(ref_name(r)).cloned();
    }
    if let Some(all) = schema.get("allOf").and_then(Value::as_array)
        && all.len() == 1
    {
        let mut inner = resolve_schema(&all[0])?;
        if let Some(o) = inner.as_object_mut() {
            if let Some(n) = schema.get("nullable") {
                o.insert("nullable".into(), n.clone());
            }
            if let Some(d) = schema.get("description") {
                o.insert("description".into(), d.clone());
            }
        }
        return Some(inner);
    }
    Some(schema.clone())
}

/// `typeLabel`: `string`, `Message[]`, `"Text" | "Voice"`
pub fn type_label(schema: &Value) -> String {
    if !schema.is_object() {
        return "none".into();
    }
    if let Some(r) = schema.get("$ref").and_then(Value::as_str) {
        return ref_name(r).to_owned();
    }
    if let Some(all) = schema.get("allOf").and_then(Value::as_array)
        && all.len() == 1
    {
        return type_label(&all[0]);
    }
    if let Some(e) = schema.get("enum").and_then(Value::as_array) {
        return e
            .iter()
            .map(|v| serde_json::to_string(v).unwrap_or_default())
            .collect::<Vec<_>>()
            .join(" | ");
    }
    if let Some(list) = schema
        .get("oneOf")
        .or_else(|| schema.get("anyOf"))
        .and_then(Value::as_array)
    {
        let mut labels: Vec<String> = vec![];
        for l in list.iter().map(type_label) {
            if !labels.contains(&l) {
                labels.push(l);
            }
        }
        return labels.join(" | ");
    }
    let ty = schema.get("type").and_then(Value::as_str);
    if ty == Some("array") {
        return format!("{}[]", type_label(get(schema, "items")));
    }
    if ty == Some("integer")
        && let Some(f) = schema.get("format").and_then(Value::as_str)
    {
        return format!("integer ({f})");
    }
    ty.unwrap_or("object").to_owned()
}

fn num(v: &Value, key: &str) -> Option<f64> {
    v.get(key).and_then(Value::as_f64)
}

fn fmt_num(n: f64) -> String {
    if n.fract() == 0. {
        format!("{}", n as i64)
    } else {
        format!("{n}")
    }
}

/// `constraints`: limits in words, `1–2000 characters`
pub fn constraints(schema: &Value) -> String {
    let Some(s) = resolve_schema(schema) else {
        return String::new();
    };
    let range = |min: Option<f64>, max: Option<f64>, unit: &str| match (min, max) {
        (min, Some(max)) => format!("{}–{}{unit}", fmt_num(min.unwrap_or(0.)), fmt_num(max)),
        (Some(min), None) if min != 0. => format!("at least {}{unit}", fmt_num(min)),
        _ => String::new(),
    };
    let mut parts = vec![
        range(num(&s, "minLength"), num(&s, "maxLength"), " characters"),
        range(num(&s, "minimum"), num(&s, "maximum"), ""),
    ];
    if let Some(m) = num(&s, "maxItems") {
        parts.push(format!("at most {} items", fmt_num(m)));
    }
    parts
        .into_iter()
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join(", ")
}

pub struct Field {
    pub name: String,
    pub ty: String,
    pub required: bool,
    pub description: String,
    pub limits: String,
}

/// `fieldsOf`: fields of an object schema
pub fn fields_of(schema: &Value) -> Vec<Field> {
    let Some(s) = resolve_schema(schema) else {
        return vec![];
    };
    let Some(props) = s.get("properties").and_then(Value::as_object) else {
        return vec![];
    };
    let required: Vec<&str> = arr(get(&s, "required"))
        .iter()
        .filter_map(Value::as_str)
        .collect();
    props
        .iter()
        .map(|(name, field)| {
            let resolved = resolve_schema(field);
            let description = field
                .get("description")
                .and_then(Value::as_str)
                .map(str::to_owned)
                .or_else(|| {
                    resolved
                        .as_ref()
                        .and_then(|r| r.get("description"))
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                })
                .unwrap_or_default();
            Field {
                name: name.clone(),
                ty: type_label(field),
                required: required.contains(&name.as_str()),
                description: plain_text(&description),
                limits: constraints(field),
            }
        })
        .collect()
}

/// `plainText`: OpenAPI descriptions use Markdown; shown as plain text
pub fn plain_text(text: &str) -> String {
    // [words](url) → words
    let mut a = String::new();
    let mut rest = text;
    while let Some(open) = rest.find('[') {
        let after = &rest[open + 1..];
        if let Some(close) = after.find(']')
            && close > 0
            && after[close + 1..].starts_with('(')
            && let Some(end) = after[close + 2..].find(')')
            && end > 0
        {
            a.push_str(&rest[..open]);
            a.push_str(&after[..close]);
            rest = &after[close + 2 + end + 1..];
        } else {
            a.push_str(&rest[..open + 1]);
            rest = after;
        }
    }
    a.push_str(rest);
    // **words** → words
    let mut b = String::new();
    let mut rest = a.as_str();
    while let Some(open) = rest.find("**") {
        let after = &rest[open + 2..];
        match after.find("**") {
            Some(close) if close > 0 && !after[..close].contains('*') => {
                b.push_str(&rest[..open]);
                b.push_str(&after[..close]);
                rest = &after[close + 2..];
            }
            _ => {
                b.push_str(&rest[..open + 2]);
                rest = after;
            }
        }
    }
    b.push_str(rest);
    // \`code\` or `code` → code
    let c = b.replace("\\`", "`").replace('`', "");
    c.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `permissionLabel`: `Channel:SendMessage` → `Send Message`
pub fn permission_label(p: &str) -> String {
    let last = p.rsplit(':').next().unwrap_or(p);
    let mut out = String::new();
    let mut prev_lower = false;
    for c in last.chars() {
        if c.is_ascii_uppercase() && prev_lower {
            out.push(' ');
        }
        prev_lower = c.is_ascii_lowercase();
        out.push(c);
    }
    out
}

fn placeholder(name: &str) -> String {
    match name {
        "emoji" => "%F0%9F%91%8D".into(),
        "token" => "YOUR_INTERACTION_TOKEN".into(),
        _ => format!("{{{name}}}"),
    }
}

/// `curlExample`
pub fn curl_example(e: &Value) -> String {
    let mut path = String::new();
    let mut rest = s(e, "path");
    while let Some(open) = rest.find('{') {
        match rest[open..].find('}') {
            Some(close) => {
                path.push_str(&rest[..open]);
                path.push_str(&placeholder(&rest[open + 1..open + close]));
                rest = &rest[open + close + 1..];
            }
            None => break,
        }
    }
    path.push_str(rest);
    let mut lines = vec![format!(
        "curl -X {} \"https://api.zrzur.com{path}\"",
        s(e, "method")
    )];
    let mode = s(get(e, "auth"), "mode");
    if mode == "user-or-bot" || mode == "user-only" {
        lines.push("  -H \"x-bot-token: YOUR_BOT_TOKEN\"".into());
    }
    if let Some(body) = get(e, "verification").get("request") {
        lines.push("  -H \"content-type: application/json\"".into());
        lines.push(format!(
            "  -d '{}'",
            serde_json::to_string(body).unwrap_or_default()
        ));
    }
    lines.join(" \\\n")
}

/// `responseExample`: the response of the live run, if any
pub fn response_example(e: &Value) -> Option<String> {
    let v = get(e, "verification");
    v.get("response")
        .or_else(|| v.get("error"))
        .map(|r| serde_json::to_string_pretty(r).unwrap_or_default())
}

/// `partsForMarkdown` has nothing to fetch here: every part is in the app.
/// Kept for the footer, which shows only where generated reference is.
pub fn shows_generated(source: &str) -> bool {
    source.lines().any(|l| {
        let name = l
            .strip_prefix("```")
            .map(|r| r.split([' ', '\t']).next().unwrap_or(""))
            .unwrap_or("");
        matches!(
            name,
            "endpoints"
                | "events"
                | "types"
                | "client-messages"
                | "errors"
                | "unsupported"
                | "ratelimits"
        )
    })
}

/// `bucketRows`: bucket, its limit, where it applies
pub fn bucket_rows() -> Vec<(String, i64, String)> {
    let meta = part("meta");
    let index = part("index");
    let mut wher: Vec<(String, Vec<String>)> = vec![];
    for e in arr(&index) {
        let rl = get(e, "rateLimit");
        let bucket = s(rl, "bucket").to_owned();
        let first = s(e, "path").split('/').nth(1).unwrap_or("");
        let scope = rl
            .get("scope")
            .and_then(Value::as_str)
            .map(|sc| format!(" ({sc})"))
            .unwrap_or_default();
        let item = format!("/{first}{scope}");
        match wher.iter_mut().find(|(b, _)| *b == bucket) {
            Some((_, set)) => {
                if !set.contains(&item) {
                    set.push(item)
                }
            }
            None => wher.push((bucket, vec![item])),
        }
    }
    wher.sort_by(|a, b| a.0.cmp(&b.0));
    let rl = get(&meta, "rateLimits");
    let default = rl.get("defaultLimit").and_then(Value::as_i64).unwrap_or(0);
    let buckets = rl
        .get("buckets")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_else(Map::new);
    wher.into_iter()
        .map(|(b, paths)| {
            let limit = buckets.get(&b).and_then(Value::as_i64).unwrap_or(default);
            (b, limit, paths.join(", "))
        })
        .collect()
}

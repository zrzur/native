//! Small JavaScript string rules the web helpers rely on (not a web file):
//! what `\s` and `String.prototype.trim` count as space, and lengths in
//! UTF-16 code units where the web compares `string.length`.

/// Whether `c` is a JavaScript `\s` character (WhiteSpace and
/// LineTerminator: `[\t\n\v\f\r    -     　﻿]`).
pub fn is_js_space(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{0B}' | '\u{0C}' | '\r' | ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200A}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202F}'
                | '\u{205F}'
                | '\u{3000}'
                | '\u{FEFF}'
    )
}

/// `text.trim()`
pub fn js_trim(text: &str) -> &str {
    text.trim_matches(is_js_space)
}

/// `text.trimEnd()`
pub fn js_trim_end(text: &str) -> &str {
    text.trim_end_matches(is_js_space)
}

/// `text.replace(/\s+/g, " ").trim()`
pub fn collapse_spaces(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for word in text.split(is_js_space).filter(|w| !w.is_empty()) {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
    out
}

/// `text.length`: UTF-16 code units
pub fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

/// `/^[0-9A-HJKMNP-TV-Z]{26}$/` (a ULID, upper case), or with `/i` when
/// `ignore_case`
pub fn is_ulid(value: &str, ignore_case: bool) -> bool {
    value.len() == 26
        && value.chars().all(|c| {
            let c = if ignore_case {
                c.to_ascii_uppercase()
            } else {
                c
            };
            c.is_ascii_digit() || (c.is_ascii_uppercase() && !matches!(c, 'I' | 'L' | 'O' | 'U'))
        })
}

/// `encodeURIComponent(text)`
pub fn encode_uri_component(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z'
            | b'a'..=b'z'
            | b'0'..=b'9'
            | b'-'
            | b'_'
            | b'.'
            | b'!'
            | b'~'
            | b'*'
            | b'\''
            | b'('
            | b')' => out.push(byte as char),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// `new Date(ms).toISOString()`: `2026-11-10T12:30:00.000Z`
pub fn iso_string(ms: i64) -> String {
    chrono::DateTime::<chrono::Utc>::from_timestamp_millis(ms)
        .map(|d| d.to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
        .unwrap_or_default()
}

/// `Date.parse(text)` for the ISO form the API and `toISOString` write;
/// `None` where the web gets `NaN`
pub fn parse_iso(text: &str) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(text.trim())
        .ok()
        .map(|d| d.timestamp_millis())
}

/// `new Date(y, m - 1, d).getTime()`: local midnight of a day in `tz` (the
/// app passes its local zone). A midnight that a clock change skips moves
/// on to the first local time that exists, as a browser does.
pub fn local_midnight<Tz: chrono::TimeZone>(tz: &Tz, day: chrono::NaiveDate) -> i64 {
    let midnight = day.and_hms_opt(0, 0, 0).unwrap_or_default();
    (0..=3)
        .find_map(|h| {
            tz.from_local_datetime(&(midnight + chrono::Duration::hours(h)))
                .earliest()
        })
        .map(|d| d.timestamp_millis())
        .unwrap_or_else(|| midnight.and_utc().timestamp_millis())
}

/// The local day of an instant in `tz`
pub fn local_day<Tz: chrono::TimeZone>(tz: &Tz, ms: i64) -> chrono::NaiveDate {
    let utc = chrono::DateTime::<chrono::Utc>::from_timestamp_millis(ms).unwrap_or_default();
    utc.with_timezone(tz).date_naive()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spaces_like_js() {
        assert_eq!(collapse_spaces("  two \u{3000}  words\n"), "two words");
        assert_eq!(js_trim("\u{FEFF} x "), "x");
        assert!(!is_js_space('\u{85}'));
    }

    #[test]
    fn ulid_and_encoding() {
        assert!(is_ulid("01HZX5Q2N7V3K8M4P6R9T0W1YA", false));
        assert!(!is_ulid("01hzx5q2n7v3k8m4p6r9t0w1ya", false));
        assert!(is_ulid("01hzx5q2n7v3k8m4p6r9t0w1ya", true));
        assert_eq!(encode_uri_component("a b/ü"), "a%20b%2F%C3%BC");
    }
}

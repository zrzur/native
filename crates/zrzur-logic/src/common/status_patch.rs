//! Port of `components/common/lib/statusPatch.ts`: the edit that sets a
//! custom status (text, emoji and expiry), for `PATCH /users/@me`
//! (`DataEditUser`). Only the "Set your status" dialog needs it.

use serde::{Deserialize, Serialize};

use super::js::{iso_string, js_trim, local_day, local_midnight, parse_iso};

/// `StatusExpiry`: when a custom status clears itself
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum StatusExpiry {
    #[default]
    #[serde(rename = "never")]
    Never,
    #[serde(rename = "30m")]
    Min30,
    #[serde(rename = "1h")]
    Hour1,
    #[serde(rename = "4h")]
    Hour4,
    #[serde(rename = "today")]
    Today,
}

/// `STATUS_EXPIRIES`, in the dialog's order
pub const STATUS_EXPIRIES: [StatusExpiry; 5] = [
    StatusExpiry::Never,
    StatusExpiry::Min30,
    StatusExpiry::Hour1,
    StatusExpiry::Hour4,
    StatusExpiry::Today,
];

const MINUTE: i64 = 60_000;

/// The `status` object of `DataEditUser` (only the fields given are sent)
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditStatus {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub emoji: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub presence: Option<String>,
}

/// The part of `DataEditUser` a status edit sends
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatusEdit {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<EditStatus>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remove: Option<Vec<String>>,
}

/// `statusExpiresAt`: the time (ISO) a status set at `now_ms` with this
/// choice runs out; "today" is the next local midnight in `tz`, at least a
/// minute away.
pub fn status_expires_at<Tz: chrono::TimeZone>(
    expiry: StatusExpiry,
    now_ms: i64,
    tz: &Tz,
) -> Option<String> {
    let at = |minutes: i64| iso_string(now_ms + minutes * MINUTE);
    match expiry {
        StatusExpiry::Min30 => Some(at(30)),
        StatusExpiry::Hour1 => Some(at(60)),
        StatusExpiry::Hour4 => Some(at(240)),
        StatusExpiry::Today => {
            let tomorrow = local_day(tz, now_ms).succ_opt()?;
            let midnight = local_midnight(tz, tomorrow);
            Some(iso_string(midnight.max(now_ms + MINUTE)))
        }
        StatusExpiry::Never => None,
    }
}

/// The options of `customStatusPatch`
#[derive(Clone, Debug, Default)]
pub struct CustomStatusOptions {
    pub emoji: Option<String>,
    pub expiry: StatusExpiry,
    /// Keep this expiry (the one already set) instead of a new choice
    pub keep_expires_at: Option<String>,
}

/// `customStatusPatch`: text, emoji and expiry go together and always
/// replace the old ones (remove `StatusText`, then set); nothing at all
/// clears it.
pub fn custom_status_patch<Tz: chrono::TimeZone>(
    text: &str,
    options: &CustomStatusOptions,
    now_ms: i64,
    tz: &Tz,
) -> StatusEdit {
    let value = js_trim(text);
    let emoji = options.emoji.as_deref().filter(|e| !e.is_empty());
    let remove = Some(vec!["StatusText".to_string()]);
    if value.is_empty() && emoji.is_none() {
        return StatusEdit {
            status: None,
            remove,
        };
    }
    let kept = options
        .keep_expires_at
        .as_deref()
        .filter(|k| !k.is_empty() && parse_iso(k).is_some_and(|at| at > now_ms))
        .map(str::to_string);
    let expires_at = kept.or_else(|| status_expires_at(options.expiry, now_ms, tz));
    StatusEdit {
        status: Some(EditStatus {
            text: (!value.is_empty()).then(|| value.to_string()),
            emoji: emoji.map(str::to_string),
            expires_at,
            presence: None,
        }),
        // always an explicit replacement: the old text, emoji and expiry go
        // first (the server keeps them for a bare repeat of the same text)
        remove,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{FixedOffset, NaiveDate, TimeZone};

    /// Local time in a zone three hours east of UTC
    fn zone() -> FixedOffset {
        FixedOffset::east_opt(3 * 3600).unwrap()
    }

    fn local(y: i32, mo: u32, d: u32, h: u32, mi: u32, s: u32) -> i64 {
        zone()
            .with_ymd_and_hms(y, mo, d, h, mi, s)
            .unwrap()
            .timestamp_millis()
    }

    fn patch(text: &str, options: CustomStatusOptions, now: i64) -> serde_json::Value {
        serde_json::to_value(custom_status_patch(text, &options, now, &zone())).unwrap()
    }

    #[test]
    fn text_only() {
        let now = local(2026, 11, 10, 12, 0, 0);
        assert_eq!(
            patch("  hello  ", Default::default(), now),
            serde_json::json!({ "status": { "text": "hello" }, "remove": ["StatusText"] })
        );
        let never = CustomStatusOptions {
            expiry: StatusExpiry::Never,
            ..Default::default()
        };
        assert_eq!(
            patch("Lunch", never, now),
            serde_json::json!({ "status": { "text": "Lunch" }, "remove": ["StatusText"] })
        );
        assert_eq!(
            patch("  ", Default::default(), now),
            serde_json::json!({ "remove": ["StatusText"] })
        );
    }

    #[test]
    fn expiry_choices() {
        let now = local(2026, 11, 10, 12, 0, 0);
        let z = zone();
        assert_eq!(status_expires_at(StatusExpiry::Never, now, &z), None);
        assert_eq!(
            status_expires_at(StatusExpiry::Min30, now, &z),
            Some(iso_string(local(2026, 11, 10, 12, 30, 0)))
        );
        assert_eq!(
            status_expires_at(StatusExpiry::Hour1, now, &z),
            Some(iso_string(local(2026, 11, 10, 13, 0, 0)))
        );
        assert_eq!(
            status_expires_at(StatusExpiry::Hour4, now, &z),
            Some(iso_string(local(2026, 11, 10, 16, 0, 0)))
        );
        assert_eq!(
            status_expires_at(StatusExpiry::Today, now, &z),
            Some(iso_string(local(2026, 11, 11, 0, 0, 0)))
        );
        let late = local(2026, 11, 10, 23, 59, 30);
        assert_eq!(
            status_expires_at(StatusExpiry::Today, late, &z),
            Some(iso_string(late + 60_000))
        );
        assert_eq!(
            iso_string(local(2026, 11, 10, 12, 30, 0)),
            "2026-11-10T09:30:00.000Z"
        );
        assert_eq!(
            local_day(&z, now),
            NaiveDate::from_ymd_opt(2026, 11, 10).unwrap()
        );
    }

    #[test]
    fn together_kept_and_emoji_alone() {
        let now = local(2026, 11, 10, 12, 0, 0);
        let o = CustomStatusOptions {
            emoji: Some("🍕".into()),
            expiry: StatusExpiry::Min30,
            ..Default::default()
        };
        assert_eq!(
            patch(" At lunch ", o, now),
            serde_json::json!({
                "status": { "text": "At lunch", "emoji": "🍕", "expires_at": iso_string(local(2026, 11, 10, 12, 30, 0)) },
                "remove": ["StatusText"]
            })
        );
        let kept = iso_string(local(2026, 11, 10, 13, 0, 0));
        let o = CustomStatusOptions {
            keep_expires_at: Some(kept.clone()),
            ..Default::default()
        };
        assert_eq!(
            patch("Away", o, now)["status"]["expires_at"],
            serde_json::json!(kept)
        );
        let past = iso_string(local(2026, 11, 10, 11, 0, 0));
        let o = CustomStatusOptions {
            keep_expires_at: Some(past),
            ..Default::default()
        };
        assert!(patch("Away", o, now)["status"].get("expires_at").is_none());
        let o = CustomStatusOptions {
            emoji: Some("🎧".into()),
            ..Default::default()
        };
        assert_eq!(
            patch("  ", o, now),
            serde_json::json!({ "status": { "emoji": "🎧" }, "remove": ["StatusText"] })
        );
        let o = CustomStatusOptions {
            expiry: StatusExpiry::Hour1,
            ..Default::default()
        };
        assert_eq!(
            patch("", o, now),
            serde_json::json!({ "remove": ["StatusText"] })
        );
    }
}

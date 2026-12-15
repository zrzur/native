//! What Discover needs before it lists a server or bot (K34): a picture
//! (server icon / bot avatar), a banner and a description. Ported from the
//! web's `discover/listingRequirements.ts` and the checklist in
//! `settings/shared/Discoverable.tsx`; used by the server's Discovery page
//! and the bot's Discover tab.

use gpui::{FontWeight, ParentElement, Styled, div, prelude::FluentBuilder, px};
use gpui_component::v_flex;
use serde_json::Value;

use crate::ui::settings::parts::{hrow, text};
use crate::ui::settings::server::layout::{start, success};

/// Lingui context of the listing-requirement strings (web `Discoverable.tsx`)
pub const LISTING_CTX: &str = "discover listing";

/// `listingRefusal`: the API refused because the listing lacks a picture,
/// a banner or a description (`FailedValidation`, each missing field
/// `icon`/`avatar`/`banner`/`description` as `required`).
pub fn listing_refused(e: &zrzur_core::ApiError) -> bool {
    let v = match e {
        zrzur_core::ApiError::Server { error, .. } => serde_json::to_value(error).ok(),
        zrzur_core::ApiError::Status { body, .. } => serde_json::from_str(body).ok(),
        _ => None,
    };
    v.is_some_and(|v| refusal_body(&v))
}

/// [`listing_refused`] on the answer's JSON body
fn refusal_body(v: &Value) -> bool {
    if v.get("type").and_then(Value::as_str) != Some("FailedValidation") {
        return false;
    }
    let Some(fields) = v.get("fields").and_then(Value::as_array) else {
        return false;
    };
    !fields.is_empty()
        && fields.iter().all(|f| {
            f.get("rule").and_then(Value::as_str) == Some("required")
                && matches!(
                    f.get("field").and_then(Value::as_str),
                    Some("icon" | "avatar" | "banner" | "description")
                )
        })
}

/// The K34 refusal in plain words
pub fn refusal_text() -> String {
    zrzur_i18n::t_ctx(
        LISTING_CTX,
        "Discover lists only servers and bots with a picture, a banner and a description. Add what's missing, then try again.",
    )
    .into_owned()
}

/// An owner action's error in the person's language, the K34 refusal in
/// plain words
pub fn listing_error(e: &zrzur_core::ApiError) -> String {
    if listing_refused(e) {
        refusal_text()
    } else {
        crate::errors::error_text(e)
    }
}

/// The checklist (`[data-discover-requirements]`): "Needed to be listed",
/// then one row per requirement, a small dot (success / danger) before its
/// label and the word "Added" / "Missing" at the end. `have`: picture,
/// banner, description.
pub fn listing_requirements(
    p: &crate::theme::Palette,
    bot: bool,
    have: [bool; 3],
    approved: bool,
) -> gpui::Div {
    let picture = if bot { "Bot avatar" } else { "Server icon" };
    let mut list = v_flex().gap(px(6.));
    for (key, ok) in [picture, "Banner", "Description"].into_iter().zip(have) {
        list = list.child(
            hrow()
                .w_full()
                .items_center()
                .gap(px(10.))
                .child(
                    div()
                        .flex_none()
                        .size(px(8.))
                        .rounded_full()
                        .bg(if ok { success() } else { p.danger }),
                )
                .child(text(
                    zrzur_i18n::t_ctx(LISTING_CTX, key).into_owned(),
                    14.,
                    20.,
                    FontWeight::NORMAL,
                    p.fg_primary,
                ))
                .child(div().flex_1())
                .child(text(
                    zrzur_i18n::t_ctx(LISTING_CTX, if ok { "Added" } else { "Missing" })
                        .into_owned(),
                    13.,
                    18.,
                    FontWeight::NORMAL,
                    p.fg_muted,
                )),
        );
    }
    v_flex()
        .gap(px(6.))
        .child(start(text(
            zrzur_i18n::t_ctx(LISTING_CTX, "Needed to be listed").into_owned(),
            12.,
            16.,
            FontWeight::SEMIBOLD,
            p.fg_secondary,
        )))
        .child(list)
        .when(approved && !have.iter().all(|h| *h), |d| {
            d.child(start(text(
                zrzur_i18n::t_ctx(LISTING_CTX, "Not shown on Discover until all three are added.")
                    .into_owned(),
                13.,
                18.,
                FontWeight::NORMAL,
                p.danger,
            )))
        })
}

/// The reason under a submit button held back by K34
pub fn listing_submit_reason(p: &crate::theme::Palette) -> gpui::Div {
    start(text(
        zrzur_i18n::t_ctx(LISTING_CTX, "Add a picture, a banner and a description to submit.")
            .into_owned(),
        13.,
        18.,
        FontWeight::NORMAL,
        p.fg_muted,
    ))
}

/// Debug builds only: a checklist preview for screenshots, set by the dev
/// commands `listrules-missing` (nothing added, never submitted),
/// `listrules-complete` (all three added, never submitted) and
/// `listrules-off` (the real state)
static PREVIEW: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// The `listrules-*` dev commands
pub fn dev(cmd: &str) {
    let value = match cmd {
        "listrules-missing" => 1,
        "listrules-complete" => 2,
        _ => 0,
    };
    PREVIEW.store(value, std::sync::atomic::Ordering::Relaxed);
}

fn preview() -> u8 {
    if cfg!(debug_assertions) {
        PREVIEW.load(std::sync::atomic::Ordering::Relaxed)
    } else {
        0
    }
}

/// What the page has, or the dev preview's
pub fn preview_have(have: [bool; 3]) -> [bool; 3] {
    match preview() {
        1 => [false; 3],
        2 => [true; 3],
        _ => have,
    }
}

/// The request's state, or "none" under the dev preview
pub fn preview_kind(kind: &'static str) -> &'static str {
    if preview() == 0 { kind } else { "none" }
}

#[cfg(test)]
mod test {
    use super::refusal_body;
    use serde_json::json;

    #[test]
    fn reads_the_k34_refusal() {
        assert!(refusal_body(&json!({
            "type": "FailedValidation",
            "error": "icon is required; banner is required",
            "fields": [
                { "field": "icon", "rule": "required" },
                { "field": "banner", "rule": "required" }
            ]
        })));
        assert!(refusal_body(&json!({
            "type": "FailedValidation",
            "fields": [{ "field": "avatar", "rule": "required" }]
        })));
    }

    #[test]
    fn leaves_other_errors_alone() {
        assert!(!refusal_body(&json!({ "type": "Banned" })));
        assert!(!refusal_body(&json!({ "type": "FailedValidation", "fields": [] })));
        assert!(!refusal_body(&json!({
            "type": "FailedValidation",
            "fields": [{ "field": "tags", "rule": "count", "max": 5 }]
        })));
        assert!(!refusal_body(&json!({
            "type": "FailedValidation",
            "fields": [{ "field": "description", "rule": "length", "max": 10 }]
        })));
    }
}

//! (lane pagesx) `components/client/LiveProfiles.tsx`: open profiles
//! follow their person live. A `UserUpdate` that changes what a profile
//! shows (picture, banner, bio, names) moves that person's generation on;
//! a profile on screen whose generation moved loads again ([`generation`]).

use std::collections::HashMap;
use std::sync::Mutex;

use zrzur_core::types::EventV1;

/// A user change that shows on a profile
const PROFILE_FIELDS: [&str; 6] = [
    "profile",
    "avatar",
    "display_name",
    "username",
    "pronouns",
    "style",
];
const CLEARED: [&str; 4] = [
    "ProfileContent",
    "ProfileBackground",
    "Avatar",
    "DisplayName",
];

static GENERATIONS: Mutex<Option<HashMap<String, u64>>> = Mutex::new(None);

/// Called for every gateway event (state.rs).
pub fn on_gateway(event: &EventV1) {
    // (the commentary strips hear their tournaments here too)
    super::commentary_strip::on_gateway(event);
    let EventV1::UserUpdate {
        id, data, clear, ..
    } = event
    else {
        return;
    };
    let data = serde_json::to_value(data).unwrap_or_default();
    let clear = serde_json::to_value(clear).unwrap_or_default();
    let touched = data.as_object().is_some_and(|o| {
        o.iter()
            .any(|(k, v)| !v.is_null() && PROFILE_FIELDS.contains(&k.as_str()))
    }) || clear.as_array().is_some_and(|a| {
        a.iter()
            .any(|f| f.as_str().is_some_and(|f| CLEARED.contains(&f)))
    });
    if touched {
        *GENERATIONS
            .lock()
            .unwrap()
            .get_or_insert_with(HashMap::new)
            .entry(id.clone())
            .or_default() += 1;
    }
}

/// How many times this person's profile changed since the app started; a
/// profile view keeps the number it loaded with and loads again when it moves.
pub fn generation(user: &str) -> u64 {
    GENERATIONS
        .lock()
        .unwrap()
        .as_ref()
        .and_then(|m| m.get(user).copied())
        .unwrap_or(0)
}

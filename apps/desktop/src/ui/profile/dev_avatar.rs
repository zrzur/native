//! (lane profile) Debug builds only, local stack only: the signed-in
//! account's picture, through the same calls the profile settings make
//! (upload to the file server's `avatars`, then `PATCH /users/@me`), so the
//! picture's colour (`avatar_tone`) can be checked with test pictures.
//!
//! - `dev-avatar <path to a png/jpg/webp>`: upload it and wear it.
//! - `dev-avatar clear`: back to the default picture.
//! - `dev-avatar banner=<path>` / `dev-avatar banner=clear`: the profile banner.
//!
//! Only ids and error texts are logged; never a token.

use gpui::{App, Entity};
use serde_json::json;

use crate::state::AppState;

pub fn set(state: &Entity<AppState>, path: &str, cx: &mut App) {
    // `dev-avatar mode=light|dark`: this session only (nothing saved), for
    // checking the profile's colours in both modes
    if let Some(mode) = path.strip_prefix("mode=") {
        let mut settings = crate::ui::kit::theme_settings(cx);
        settings.dark = mode != "light";
        crate::ui::kit::set_theme(settings, cx);
        return;
    }
    let s = state.read(cx);
    let Some(api) = s.api.clone() else {
        log::warn!("dev-avatar: not signed in");
        return;
    };
    // `dev-avatar status=<words_with_underscores>` / `status=clear`: the
    // custom status (the bubble on the banner's edge)
    if let Some(words) = path.strip_prefix("status=") {
        let body = if words == "clear" {
            json!({ "remove": ["StatusText"] })
        } else {
            json!({ "status": { "text": words.replace('_', " "), "presence": "Online" } })
        };
        cx.spawn(async move |_cx| {
            match crate::runtime::run(async move { api.edit_me_json(body).await }).await {
                Ok(Ok(_)) => log::info!("dev-avatar: status set"),
                Ok(Err(e)) => log::warn!("dev-avatar: {e:?}"),
                Err(e) => log::warn!("dev-avatar: {e}"),
            }
        })
        .detach();
        return;
    }
    let (banner, path) = match path.strip_prefix("banner=") {
        Some(p) => (true, p),
        None => (false, path),
    };
    if path == "clear" {
        let body = if banner {
            json!({ "remove": ["ProfileBackground"] })
        } else {
            json!({ "remove": ["Avatar"] })
        };
        cx.spawn(async move |_cx| {
            match crate::runtime::run(async move { api.edit_me_json(body).await }).await {
                Ok(Ok(_)) => log::info!("dev-avatar: cleared"),
                Ok(Err(e)) => log::warn!("dev-avatar: {e:?}"),
                Err(e) => log::warn!("dev-avatar: {e}"),
            }
        })
        .detach();
        return;
    }
    let Some(base) = s
        .config
        .as_ref()
        .and_then(|c| c.files_url())
        .map(|b| b.to_string())
    else {
        log::warn!("dev-avatar: no file server");
        return;
    };
    let bytes = match std::fs::read(path) {
        Ok(b) if b.len() <= 4 * 1024 * 1024 => b,
        Ok(_) => {
            log::warn!("dev-avatar: file too big");
            return;
        }
        Err(e) => {
            log::warn!("dev-avatar: {e}");
            return;
        }
    };
    let lower = path.to_ascii_lowercase();
    let kind = if lower.ends_with(".png") {
        "image/png"
    } else if lower.ends_with(".webp") {
        "image/webp"
    } else {
        "image/jpeg"
    };
    let name = std::path::Path::new(path)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("avatar.png")
        .to_owned();
    let fut = async move {
        let id = api
            .upload(
                &base,
                if banner { "backgrounds" } else { "avatars" },
                &name,
                &bytes,
                kind,
            )
            .await?;
        api.edit_me_json(if banner {
            json!({ "profile": { "background": id } })
        } else {
            json!({ "avatar": id })
        })
        .await
    };
    cx.spawn(async move |_cx| match crate::runtime::run(fut).await {
        Ok(Ok(_)) => log::info!("dev-avatar: worn"),
        Ok(Err(e)) => log::warn!("dev-avatar: {e:?}"),
        Err(e) => log::warn!("dev-avatar: {e}"),
    })
    .detach();
}

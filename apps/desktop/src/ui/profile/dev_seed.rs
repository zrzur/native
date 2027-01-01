//! Debug builds only, local stack only: put one community design on the
//! shelves and take it away again, through the app's own session (lane
//! profilex screenshots of full shelves).
//!
//! - `seed-design <kind> <png path> <name>`: upload to the `decorations`
//!   tag, publish (`POST /community/<kind>` with `submit` and the creator's
//!   promise), log the new id.
//! - `unseed-design <id>`: withdraw (`archive`) then delete it for good.
//!
//! Only ids and error texts are logged; never a token.

use gpui::{App, Entity};
use serde_json::{Value, json};

use crate::state::AppState;

/// `CREATOR_TERMS_VERSION` (communityApi.ts)
const TERMS: &str = "2026-11-15";

pub fn seed(state: &Entity<AppState>, kind: &str, path: &str, name: &str, cx: &mut App) {
    let s = state.read(cx);
    let (Some(api), Some(base)) = (s.api.clone(), s.config.as_ref().and_then(|c| c.files_url()))
    else {
        log::warn!("seed-design: not signed in");
        return;
    };
    let (kind, path, name) = (kind.to_owned(), path.to_owned(), name.to_owned());
    if !matches!(
        kind.as_str(),
        "decorations" | "nameplates" | "effects" | "frames"
    ) {
        log::warn!("seed-design: unknown kind");
        return;
    }
    let fut = async move {
        let bytes =
            std::fs::read(&path).map_err(|e| zrzur_core::ApiError::Decode(e.to_string()))?;
        let file = api
            .upload(&base, "decorations", "design.png", &bytes, "image/png")
            .await?;
        let body = json!({
            "name": name,
            "file": file,
            "tags": ["test"],
            "submit": true,
            "rights": { "confirmed": true, "terms_version": TERMS },
        });
        let item: Value = api.publish_community_item(&kind, body).await?;
        Ok::<_, zrzur_core::ApiError>(
            item.get("_id")
                .or_else(|| item.get("id"))
                .and_then(Value::as_str)
                .unwrap_or("?")
                .to_owned(),
        )
    };
    cx.spawn(async move |_cx| match crate::runtime::run(fut).await {
        Ok(Ok(id)) => log::info!("seed-design: published {id}"),
        Ok(Err(e)) => log::warn!("seed-design: {e:?}"),
        Err(e) => log::warn!("seed-design: {e}"),
    })
    .detach();
}

pub fn unseed(state: &Entity<AppState>, id: &str, cx: &mut App) {
    let Some(api) = state.read(cx).api.clone() else {
        return;
    };
    if !id.chars().all(|c| c.is_ascii_alphanumeric()) {
        return;
    }
    let id = id.to_owned();
    let fut = async move {
        api.archive_community_item(&id).await?;
        api.delete_community_item(&id).await?;
        Ok::<_, zrzur_core::ApiError>(id)
    };
    cx.spawn(async move |_cx| match crate::runtime::run(fut).await {
        Ok(Ok(id)) => log::info!("unseed-design: deleted {id}"),
        Ok(Err(e)) => log::warn!("unseed-design: {e:?}"),
        Err(e) => log::warn!("unseed-design: {e}"),
    })
    .detach();
}

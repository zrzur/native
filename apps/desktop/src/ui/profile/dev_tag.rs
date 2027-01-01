//! (lane badges) Debug builds only, local stack only: a server tag worn by
//! the signed-in account, through the same typed calls the settings pages
//! make (`ServerTagSettings.tsx` turn on + save, `ServerTagSetting.tsx`
//! wear), so the tag pill can be checked in chat and member lists.
//!
//! - `wear-tag <server> <TAG> [badge] [#colour]`: turn the `server_tag` perk
//!   on, save `{ tag, badge, colour }`, wear it.
//! - `unwear-tag`: wear none.
//!
//! Only ids and error texts are logged; never a token.

use gpui::{App, Entity};
use serde_json::{Value, json};

use crate::state::AppState;

pub fn wear(
    state: &Entity<AppState>,
    server: &str,
    tag: &str,
    badge: &str,
    colour: &str,
    cx: &mut App,
) {
    let Some(api) = state.read(cx).api.clone() else {
        log::warn!("wear-tag: not signed in");
        return;
    };
    let ok_id = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric());
    if !ok_id(server) || tag.is_empty() || tag.chars().count() > 4 {
        log::warn!("wear-tag: wants <server> <TAG of 1-4>");
        return;
    }
    let (server, body) = (
        server.to_owned(),
        json!({ "tag": tag, "badge": badge, "colour": colour }),
    );
    let fut = async move {
        // already on is fine: the save below says whether the tag may be set
        if let Err(e) = api.server_perk_on(&server, "server_tag").await {
            log::warn!("wear-tag: perk on: {e:?}");
        }
        let _: Value = api.server_set_tag(&server, &body).await?;
        api.wear_server_tag(Some(&server)).await
    };
    cx.spawn(async move |_cx| match crate::runtime::run(fut).await {
        Ok(Ok(_)) => log::info!("wear-tag: worn"),
        Ok(Err(e)) => log::warn!("wear-tag: {e:?}"),
        Err(e) => log::warn!("wear-tag: {e}"),
    })
    .detach();
}

pub fn unwear(state: &Entity<AppState>, cx: &mut App) {
    let Some(api) = state.read(cx).api.clone() else {
        return;
    };
    cx.spawn(async move |_cx| {
        match crate::runtime::run(async move { api.wear_server_tag(None).await }).await {
            Ok(Ok(_)) => log::info!("unwear-tag: done"),
            Ok(Err(e)) => log::warn!("unwear-tag: {e:?}"),
            Err(e) => log::warn!("unwear-tag: {e}"),
        }
    })
    .detach();
}

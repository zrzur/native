//! Is there a newer Zrzur? (the Tauri app's `updater.rs`, and the web's
//! `swUpdate.ts`: the app never updates or restarts by itself; it says a
//! new version is ready and the person chooses.)
//!
//! The feed is fixed at build time: `ZRZUR_UPDATE_FEED=https://…/latest.json`
//! (the Tauri updater's format: `version`, and `platforms.windows-x86_64.url`
//! or a top-level `url`). A build without it never looks (as today's
//! desktop releases, whose updater stays off until Maher sets the feed).
//!
//! When: once, 10 s after the start (not at a login start, like the Tauri
//! app with `--hidden`), then every 12 hours while it runs. When newer: the
//! title bar shows "Update" (web `Titlebar.tsx` `UpdateSlot`, tooltip "A new
//! version of Zrzur is ready"); pressing it opens the download in the
//! browser. No silent download or install.

use std::sync::Mutex;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{AnyElement, App, AsyncApp, Entity, px};

use crate::state::AppState;

const FEED: Option<&str> = option_env!("ZRZUR_UPDATE_FEED");
const FIRST_CHECK: Duration = Duration::from_secs(10);
const EVERY: Duration = Duration::from_secs(12 * 60 * 60);
/// Where "Update" goes when the feed names no download of its own
const FALLBACK_PAGE: &str = "https://zrzur.com";

#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub version: String,
    /// https, on zrzur.com or github.com
    pub url: String,
}

static PENDING: Mutex<Option<Found>> = Mutex::new(None);

/// The update waiting to be taken, if any
pub fn pending() -> Option<Found> {
    PENDING.lock().ok()?.clone()
}

fn feed() -> Option<&'static str> {
    FEED.map(str::trim).filter(|f| f.starts_with("https://"))
}

/// Version parts: numbers, and whether it is a pre-release (`-beta.N`)
fn parse_version(v: &str) -> Option<(Vec<u64>, bool)> {
    let v = v.trim().trim_start_matches('v');
    let (main, pre) = match v.split_once(['-', '+']) {
        Some((m, p)) => (m, !p.is_empty()),
        None => (v, false),
    };
    let nums = main.split('.').map(|p| p.parse().ok()).collect::<Option<Vec<u64>>>()?;
    (!nums.is_empty()).then_some((nums, pre))
}

/// Is `remote` newer than `current`?
pub fn newer(remote: &str, current: &str) -> bool {
    let (Some((mut r, rpre)), Some((mut c, cpre))) = (parse_version(remote), parse_version(current)) else { return false };
    let n = r.len().max(c.len());
    r.resize(n, 0);
    c.resize(n, 0);
    match r.cmp(&c) {
        std::cmp::Ordering::Greater => true,
        std::cmp::Ordering::Less => false,
        std::cmp::Ordering::Equal => cpre && !rpre,
    }
}

/// Only https links on Zrzur's own site or its GitHub releases
fn allowed(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else { return false };
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if host.contains('@') || host.contains(':') {
        return false;
    }
    host == "zrzur.com" || host.ends_with(".zrzur.com") || host == "github.com"
}

/// Reads a feed answer; `None` when it is not newer or not usable
pub fn read_feed(body: &serde_json::Value, current: &str) -> Option<Found> {
    let version = body.get("version")?.as_str()?.to_owned();
    if !newer(&version, current) {
        return None;
    }
    let candidates = [
        body.pointer("/platforms/windows-x86_64/url"),
        body.pointer("/platforms/windows-x86_64-nsis/url"),
        body.get("url"),
    ];
    let url = candidates
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str())
        .find(|u| allowed(u))
        .unwrap_or(FALLBACK_PAGE)
        .to_owned();
    Some(Found { version, url })
}

async fn check(feed: &'static str) -> anyhow::Result<Option<Found>> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .user_agent(format!("Zrzur/{}", super::identity::VERSION))
        .build()?;
    let body: serde_json::Value = client.get(feed).send().await?.error_for_status()?.json().await?;
    Ok(read_feed(&body, super::identity::VERSION))
}

pub fn start(state: Entity<AppState>, cx: &mut App) {
    let Some(feed) = feed() else { return };
    if super::autostart::started_at_login() {
        return;
    }
    cx.spawn(async move |cx: &mut AsyncApp| {
        let mut wait = FIRST_CHECK;
        loop {
            cx.background_executor().timer(wait).await;
            wait = EVERY;
            match crate::runtime::run(check(feed)).await {
                Ok(Ok(Some(found))) => {
                    log::info!("update {} found", found.version);
                    let changed = PENDING.lock().map(|mut p| p.replace(found.clone()) != Some(found)).unwrap_or(false);
                    if changed {
                        state.update(cx, |_, cx| cx.notify());
                    }
                }
                Ok(Ok(None)) => {}
                Ok(Err(e)) | Err(e) => log::warn!("update check failed: {e}"),
            }
        }
    })
    .detach();
}

/// The title bar's "Update" button (web `Titlebar.tsx`: `Button size="xs"`
/// in `UpdateSlot`, before the window buttons), or nothing.
pub fn title_bar_button(cx: &App) -> Option<AnyElement> {
    use crate::ui::settings::parts::{Variant, button};
    use gpui_component::tooltip::Tooltip;
    use zrzur_i18n::t;

    let found = pending()?;
    let p = crate::ui::colors(cx);
    Some(
        gpui::div()
            .h_full()
            .flex()
            .items_center()
            .px(px(8.))
            .child(
                button(&p, "titlebar-update", t("Update").into_owned(), Variant::Filled)
                    .h(px(28.))
                    .px(px(10.))
                    .text_size(px(13.))
                    .tooltip(|window, cx| Tooltip::new(t("A new version of Zrzur is ready").into_owned()).build(window, cx))
                    .on_click(move |_, _, cx| cx.open_url(&found.url)),
            )
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        assert!(newer("26.6.0", "26.5.9"));
        assert!(newer("v26.5.1", "26.5.0"));
        assert!(newer("26.5.0", "26.5.0-beta.3"));
        assert!(!newer("26.5.0-beta.3", "26.5.0"));
        assert!(!newer("26.5.0", "26.5.0"));
        assert!(!newer("0.1.0", "26.5.0"));
        assert!(!newer("garbage", "26.5.0"));
    }

    #[test]
    fn feed_reading() {
        let body = serde_json::json!({
            "version": "26.6.0",
            "platforms": { "windows-x86_64": { "url": "https://github.com/zrzur/desktop/releases/download/v26.6.0/Zrzur-setup.exe" } }
        });
        let f = read_feed(&body, "26.5.0").unwrap();
        assert!(f.url.starts_with("https://github.com/zrzur/"));
        let evil = serde_json::json!({ "version": "99.0.0", "url": "https://evil.example/x.exe" });
        assert_eq!(read_feed(&evil, "26.5.0").unwrap().url, FALLBACK_PAGE);
        let evil2 = serde_json::json!({ "version": "99.0.0", "url": "https://zrzur.com@evil.example/" });
        assert_eq!(read_feed(&evil2, "26.5.0").unwrap().url, FALLBACK_PAGE);
        assert!(read_feed(&serde_json::json!({ "version": "26.4.0" }), "26.5.0").is_none());
    }
}

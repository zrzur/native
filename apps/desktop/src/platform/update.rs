//! Is there a newer Zrzur? (the Tauri app's `updater.rs`, and the web's
//! `swUpdate.ts`: the app never updates or restarts by itself; it says a
//! new version is ready and the person chooses.)
//!
//! The feed is fixed at build time: `ZRZUR_UPDATE_FEED=https://…/latest.json`
//! (the Tauri updater's format: `version`, and `platforms.windows-x86_64.url`
//! or a top-level `url`, plus `sha256` beside the url). A build without it
//! never looks (as today's desktop releases, whose updater stays off until
//! Maher sets the feed). For testing, the same variable at run time may
//! name a feed on this computer only (`http://127.0.0.1:<port>/…`).
//!
//! When: once, 10 s after the start (not at a login start, like the Tauri
//! app with `--hidden`), then every 12 hours while it runs. When newer: the
//! title bar shows "Update" (web `Titlebar.tsx` `UpdateSlot`, tooltip "A new
//! version of Zrzur is ready").
//!
//! (lane parity) When the feed gives the installer with its SHA-256,
//! pressing "Update" downloads it inside the app ("Updating… 42%"), checks
//! the SHA-256, and then offers "Restart now": the installer runs silently
//! (`/S`), and Zrzur starts again when it is done. A file whose SHA-256
//! does not match is deleted and never run. A feed without a SHA-256 keeps
//! the old way: the download page opens in the browser.
//!
//! (decision K35) The installer must also carry Zrzur's own Ed25519
//! signature (minisign, [`sig`]): `signature` beside the url (the
//! `.minisig` file, base64, as the Tauri feed) or `signature_url` (same
//! host rules as the url). The trusted comment names the version. An
//! installer without a good signature is deleted and never run; a feed
//! entry without one is not installed from the app.
//!
//! "Restart now" starts the installer itself with its arguments (`/S
//! /relaunch`), no shell in between; the installer ends this copy, installs
//! and starts the new one (`packaging/windows/installer.nsi`).

mod sig;

use std::path::PathBuf;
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
/// No installer is this big
const MAX_BYTES: u64 = 512 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub version: String,
    /// https, on zrzur.com or Zrzur's GitHub (or the test feed's own origin)
    pub url: String,
    /// The installer's SHA-256 (hex), when the feed gives it
    pub sha256: Option<String>,
    /// The installer's minisign signature, when the feed gives it
    pub signature: Option<SigSource>,
}

/// Where the signature is
#[derive(Clone, Debug, PartialEq)]
pub enum SigSource {
    /// In the feed (`signature`: the `.minisig` text, or it in base64)
    Inline(String),
    /// A `.minisig` file (`signature_url`), on an allowed host
    Url(String),
}

/// No signature file is this big
const MAX_SIG_BYTES: usize = 64 * 1024;

impl Found {
    /// Can it be installed from inside the app? (an installer with its
    /// SHA-256 and its signature)
    pub fn installable(&self) -> bool {
        let file = self
            .url
            .split(['?', '#'])
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase();
        // (lane xplat) Linux: an AppImage replaces the running AppImage
        let appimage = file.ends_with(".appimage") && running_appimage().is_some();
        self.sha256.is_some() && self.signature.is_some() && (file.ends_with(".exe") || appimage)
    }
}

/// Where to get Zrzur by hand (an update that cannot be installed here)
const DOWNLOAD_PAGE: &str = "https://zrzur.com/download";

/// Where the in-app update is
#[derive(Clone, Debug, PartialEq)]
pub enum Stage {
    /// Nothing started (or a try failed: "Update" again)
    Waiting,
    Downloading {
        done: u64,
        total: Option<u64>,
    },
    /// Downloaded and checked: "Restart now"
    Ready(PathBuf),
    /// The download or its check failed: "Update failed", a press tries again
    Failed,
}

static PENDING: Mutex<Option<Found>> = Mutex::new(None);
static STAGE: Mutex<Stage> = Mutex::new(Stage::Waiting);

/// The update waiting to be taken, if any
pub fn pending() -> Option<Found> {
    PENDING.lock().ok()?.clone()
}

pub fn stage() -> Stage {
    STAGE.lock().map(|s| s.clone()).unwrap_or(Stage::Waiting)
}

fn set_stage(s: Stage) {
    if let Ok(mut st) = STAGE.lock() {
        *st = s;
    }
}

/// `http://` on this computer only (127.0.0.1, localhost, [::1])
pub fn is_loopback_http(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("http://") else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if authority.contains('@') {
        return false;
    }
    let host = match authority.strip_prefix('[') {
        Some(v6) => v6.split(']').next().unwrap_or_default(),
        None => authority.split(':').next().unwrap_or_default(),
    };
    matches!(host, "127.0.0.1" | "localhost" | "::1")
}

/// The origin (`scheme://host:port`) of a URL
fn origin(url: &str) -> &str {
    let after = url.find("://").map(|i| i + 3).unwrap_or(0);
    let end = url[after..]
        .find(['/', '?', '#'])
        .map(|i| after + i)
        .unwrap_or(url.len());
    &url[..end]
}

/// The feed: the build's (https), or a test feed on this computer given at
/// run time
fn feed() -> Option<String> {
    // (secfix) development builds only: a release reads the build's feed
    #[cfg(debug_assertions)]
    if let Ok(f) = std::env::var("ZRZUR_UPDATE_FEED") {
        let f = f.trim();
        if is_loopback_http(f) {
            return Some(f.to_owned());
        }
    }
    FEED.map(str::trim)
        .filter(|f| f.starts_with("https://"))
        .map(str::to_owned)
}

/// Version parts: numbers, and whether it is a pre-release (`-beta.N`)
fn parse_version(v: &str) -> Option<(Vec<u64>, bool)> {
    let v = v.trim().trim_start_matches('v');
    let (main, pre) = match v.split_once(['-', '+']) {
        Some((m, p)) => (m, !p.is_empty()),
        None => (v, false),
    };
    let nums = main
        .split('.')
        .map(|p| p.parse().ok())
        .collect::<Option<Vec<u64>>>()?;
    (!nums.is_empty()).then_some((nums, pre))
}

/// Is `remote` newer than `current`?
pub fn newer(remote: &str, current: &str) -> bool {
    let (Some((mut r, rpre)), Some((mut c, cpre))) =
        (parse_version(remote), parse_version(current))
    else {
        return false;
    };
    let n = r.len().max(c.len());
    r.resize(n, 0);
    c.resize(n, 0);
    match r.cmp(&c) {
        std::cmp::Ordering::Greater => true,
        std::cmp::Ordering::Less => false,
        std::cmp::Ordering::Equal => cpre && !rpre,
    }
}

/// Only https links on Zrzur's own site or Zrzur's GitHub; a test feed on
/// this computer may also point at its own origin
fn allowed(url: &str, feed: &str) -> bool {
    if is_loopback_http(feed) && is_loopback_http(url) && origin(url) == origin(feed) {
        return true;
    }
    // (secfix) read as the HTTP client will (`..` and `%2e` resolved), so
    // `github.com/zrzur/../evil/` is someone else's GitHub
    let Ok(u) = reqwest::Url::parse(url) else {
        return false;
    };
    if u.scheme() != "https"
        || !u.username().is_empty()
        || u.password().is_some()
        || u.port().is_some()
    {
        return false;
    }
    let Some(host) = u.host_str() else {
        return false;
    };
    host == "zrzur.com"
        || host.ends_with(".zrzur.com")
        || (host == "github.com" && u.path_segments().and_then(|mut p| p.next()) == Some("zrzur"))
}

fn is_sha256(s: &str) -> bool {
    s.len() == 64 && s.chars().all(|c| c.is_ascii_hexdigit())
}

/// Reads a feed answer; `None` when it is not newer or not usable
pub fn read_feed(body: &serde_json::Value, current: &str, feed: &str) -> Option<Found> {
    let version = body.get("version")?.as_str()?.to_owned();
    if !newer(&version, current) {
        return None;
    }
    // (secfix) a stable build is offered stable releases only (the version,
    // with its `-beta.N`, is bound by the signature)
    let pre = |v: &str| parse_version(v).is_some_and(|(_, pre)| pre);
    if pre(&version) && !pre(current) {
        return None;
    }
    // (lane xplat) this system's entry (the Tauri updater's keys); never
    // another system's file
    #[cfg(windows)]
    let keys = [
        "/platforms/windows-x86_64",
        "/platforms/windows-x86_64-nsis",
    ];
    #[cfg(target_os = "linux")]
    let keys = [
        if cfg!(target_arch = "aarch64") {
            "/platforms/linux-aarch64"
        } else {
            "/platforms/linux-x86_64"
        },
        "/platforms/linux-x86_64-appimage",
    ];
    #[cfg(target_os = "macos")]
    let keys = [
        if cfg!(target_arch = "aarch64") {
            "/platforms/darwin-aarch64"
        } else {
            "/platforms/darwin-x86_64"
        },
        "/platforms/darwin-universal",
    ];
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    let keys: [&str; 0] = [];
    let candidates = keys.iter().map(|k| body.pointer(k)).chain([Some(body)]);
    let pick = candidates
        .into_iter()
        .flatten()
        .filter_map(|entry| Some((entry.get("url")?.as_str()?, entry)))
        .find(|(u, _)| allowed(u, feed));
    match pick {
        Some((url, entry)) => {
            fn field<'a>(entry: &'a serde_json::Value, k: &str) -> Option<&'a str> {
                entry
                    .get(k)
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
            }
            let signature = match (field(entry, "signature"), field(entry, "signature_url")) {
                (Some(s), _) if s.len() <= MAX_SIG_BYTES => Some(SigSource::Inline(s.to_owned())),
                (None, Some(u)) if allowed(u, feed) => Some(SigSource::Url(u.to_owned())),
                _ => None,
            };
            Some(Found {
                version,
                url: url.to_owned(),
                sha256: field(entry, "sha256")
                    .map(str::to_ascii_lowercase)
                    .filter(|s| is_sha256(s)),
                signature,
            })
        }
        None => Some(Found {
            version,
            url: FALLBACK_PAGE.to_owned(),
            sha256: None,
            signature: None,
        }),
    }
}

async fn check(feed: String) -> anyhow::Result<Option<Found>> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .user_agent(format!("Zrzur/{}", super::identity::VERSION))
        .build()?;
    let body: serde_json::Value = client
        .get(&feed)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    Ok(read_feed(&body, super::identity::VERSION, &feed))
}

/// The app state and the check while it runs (lane toggles: dropping the
/// loop stops it)
struct Checks {
    state: Entity<AppState>,
    #[allow(dead_code)]
    task: Option<gpui::Task<()>>,
}
impl gpui::Global for Checks {}

pub fn start(state: Entity<AppState>, cx: &mut App) {
    cx.set_global(Checks { state, task: None });
    if super::autostart::started_at_login() {
        return;
    }
    set_enabled(crate::desktop::current().update_check, cx);
}

/// (lane toggles) Settings › Desktop "Check for updates": on starts the
/// check (10 s later, then every 12 hours), off drops it at once.
pub fn set_enabled(on: bool, cx: &mut App) {
    let Some(state) = cx.try_global::<Checks>().map(|c| c.state.clone()) else {
        return;
    };
    if !on {
        cx.global_mut::<Checks>().task = None;
        return;
    }
    let Some(feed) = feed() else { return };
    if cx.global::<Checks>().task.is_some() {
        return;
    }
    let task = cx.spawn(async move |cx: &mut AsyncApp| {
        let mut wait = FIRST_CHECK;
        loop {
            cx.background_executor().timer(wait).await;
            wait = EVERY;
            match crate::runtime::run(check(feed.clone())).await {
                Ok(Ok(Some(found))) => {
                    log::info!("update {} found", found.version);
                    let changed = PENDING
                        .lock()
                        .map(|mut p| p.replace(found.clone()) != Some(found))
                        .unwrap_or(false);
                    if changed {
                        state.update(cx, |_, cx| cx.notify());
                    }
                }
                Ok(Ok(None)) => {}
                Ok(Err(e)) | Err(e) => log::warn!("update check failed: {e}"),
            }
        }
    });
    cx.global_mut::<Checks>().task = Some(task);
}

/// Lowercase hex
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The keys an installer may be signed with: the built-in ones; a
/// development build also takes a test key (`ZRZUR_UPDATE_TEST_KEY=<.pub
/// file>`, with the loopback test feed). A release build never does.
fn trusted_keys() -> Vec<String> {
    #[allow(unused_mut)]
    let mut keys: Vec<String> = sig::TRUSTED_KEYS.iter().map(|k| (*k).to_owned()).collect();
    #[cfg(debug_assertions)]
    if let Some(k) =
        std::env::var_os("ZRZUR_UPDATE_TEST_KEY").and_then(|p| std::fs::read_to_string(p).ok())
    {
        keys.push(k);
    }
    keys
}

/// The signature text: from the feed, or fetched (small, allowed host)
async fn signature_text(client: &reqwest::Client, found: &Found) -> anyhow::Result<String> {
    match &found.signature {
        Some(SigSource::Inline(s)) => Ok(s.clone()),
        Some(SigSource::Url(u)) => {
            let res = client.get(u).send().await?.error_for_status()?;
            if res
                .content_length()
                .is_some_and(|l| l > MAX_SIG_BYTES as u64)
            {
                anyhow::bail!("signature too big");
            }
            let bytes = res.bytes().await?;
            if bytes.len() > MAX_SIG_BYTES {
                anyhow::bail!("signature too big");
            }
            Ok(String::from_utf8(bytes.to_vec())?)
        }
        None => Err(sig::SigError::Missing.into()),
    }
}

/// Downloads the installer into the data folder, hashing it on the way;
/// `Ok(path)` only when the SHA-256 matches and Zrzur's signature checks out
async fn download(
    found: Found,
    progress: impl Fn(u64, Option<u64>) + Send + 'static,
) -> anyhow::Result<PathBuf> {
    use sha2::Digest as _;
    use std::io::Write as _;

    let expected = found
        .sha256
        .clone()
        .ok_or_else(|| anyhow::anyhow!("no sha256"))?;
    let dir = crate::session::data_dir().join("update");
    std::fs::create_dir_all(&dir)?;
    let safe_version: String = found
        .version
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-'))
        .collect();
    let path = dir.join(format!("Zrzur-{safe_version}-setup.exe"));
    let part = dir.join(format!("Zrzur-{safe_version}-setup.part"));
    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        // (secfix) a stalled server ends the download instead of leaving it
        // at "Downloading" until the app restarts
        .read_timeout(Duration::from_secs(60))
        .user_agent(format!("Zrzur/{}", super::identity::VERSION))
        .build()?;
    // the signature first: no signature, no download
    let signature = signature_text(&client, &found).await?;
    let mut res = client.get(&found.url).send().await?.error_for_status()?;
    let total = res.content_length();
    if total.is_some_and(|t| t > MAX_BYTES) {
        anyhow::bail!("installer too big");
    }
    let mut file = std::fs::File::create(&part)?;
    let mut hasher = sha2::Sha256::new();
    let mut prehash = sig::Prehash::new();
    let mut done = 0u64;
    while let Some(chunk) = res.chunk().await? {
        done += chunk.len() as u64;
        if done > MAX_BYTES {
            drop(file);
            let _ = std::fs::remove_file(&part);
            anyhow::bail!("installer too big");
        }
        hasher.update(&chunk);
        prehash.update(&chunk);
        file.write_all(&chunk)?;
        progress(done, total);
    }
    file.flush()?;
    drop(file);
    let got = hex(&hasher.finalize());
    if got != expected {
        let _ = std::fs::remove_file(&part);
        anyhow::bail!("sha256 does not match");
    }
    let keys = trusted_keys();
    let keys: Vec<&str> = keys.iter().map(String::as_str).collect();
    if let Err(e) = sig::verify(&prehash.finish(), Some(&signature), &keys, &found.version) {
        let _ = std::fs::remove_file(&part);
        anyhow::bail!("update refused: {e}");
    }
    let _ = std::fs::remove_file(&path);
    std::fs::rename(&part, &path)?;
    Ok(path)
}

/// Development command `parity-update`: as if "Update" were pressed
/// (download and check only; it never runs the installer)
#[cfg(debug_assertions)]
pub fn dev_begin(cx: &mut App) {
    if let Some(found) = pending().filter(Found::installable) {
        begin(found, cx);
    }
}

/// "Update" pressed: the download starts (once)
fn begin(found: Found, cx: &mut App) {
    if !matches!(stage(), Stage::Waiting) {
        return;
    }
    set_stage(Stage::Downloading {
        done: 0,
        total: None,
    });
    cx.refresh_windows();
    cx.spawn(async move |cx: &mut AsyncApp| {
        let job = crate::runtime::run(download(found, |done, total| {
            set_stage(Stage::Downloading { done, total })
        }));
        // the title bar follows the progress (four times a second, while it moves)
        let ticker = cx.spawn(async move |cx: &mut AsyncApp| {
            let mut shown = Stage::Waiting;
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(250))
                    .await;
                let now = stage();
                if now != shown {
                    shown = now.clone();
                    cx.update(|cx| crate::redraw::main(cx));
                }
                if !matches!(now, Stage::Downloading { .. }) {
                    break;
                }
            }
        });
        match job.await {
            Ok(Ok(path)) => {
                log::info!("update downloaded and checked");
                set_stage(Stage::Ready(path));
            }
            Ok(Err(e)) | Err(e) => {
                log::warn!("update download failed: {e}");
                set_stage(Stage::Failed);
            }
        }
        drop(ticker);
        cx.update(|cx| cx.refresh_windows());
    })
    .detach();
}

/// (lane xplat) The AppImage this copy runs from (`$APPIMAGE`, set by the
/// AppImage runtime); Linux only
fn running_appimage() -> Option<PathBuf> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    std::env::var_os("APPIMAGE")
        .map(PathBuf::from)
        .filter(|p| p.is_file())
}

/// The installed copy (the installer's `$LOCALAPPDATA\Programs\Zrzur`),
/// else this one
fn relaunch_target() -> Option<PathBuf> {
    let installed =
        dirs::data_local_dir().map(|d| d.join("Programs").join("Zrzur").join("zrzur.exe"));
    installed
        .filter(|p| p.exists())
        .or_else(|| std::env::current_exe().ok())
}

/// "Restart now": the checked installer runs silently once Zrzur has
/// ended, then the new Zrzur starts
fn restart(installer: PathBuf, cx: &mut App) {
    if !installer.exists() {
        set_stage(Stage::Waiting);
        cx.refresh_windows();
        return;
    }
    let Some(exe) = relaunch_target() else { return };
    #[cfg(windows)]
    {
        // the checked installer itself, its arguments as arguments (no
        // command line for a shell to read): it waits for this copy to end
        // (ending it if it has not), installs silently and starts the new
        // one (`/relaunch`, packaging/windows/installer.nsi)
        let _ = exe;
        match std::process::Command::new(&installer)
            .args(["/S", "/relaunch"])
            .spawn()
        {
            Ok(_) => cx.quit(),
            Err(e) => log::warn!("installer not started: {e}"),
        }
    }
    // (lane xplat) Linux: the checked AppImage takes the old one's place
    // (copied beside it, then renamed over it: the running copy keeps its
    // file), and the new one starts once this one has ended
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let _ = exe;
        let Some(target) = running_appimage() else {
            return;
        };
        let next = target.with_extension("new");
        let placed = std::fs::copy(&installer, &next).is_ok()
            && std::fs::set_permissions(&next, std::fs::Permissions::from_mode(0o755)).is_ok()
            && std::fs::rename(&next, &target).is_ok();
        let _ = std::fs::remove_file(&installer);
        if !placed {
            let _ = std::fs::remove_file(&next);
            log::warn!("update: the AppImage could not be replaced");
            set_stage(Stage::Waiting);
            cx.refresh_windows();
            return;
        }
        match std::process::Command::new(&target)
            .arg(crate::desktop::RELAUNCH_ARG)
            .spawn()
        {
            Ok(_) => cx.quit(),
            Err(e) => log::warn!("update: the new AppImage did not start: {e}"),
        }
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let _ = (installer, exe);
    }
}

/// (lane giftupd) The title bar's update icon (Maher 2026-12-15, as
/// Discord: whenever an update exists, a green download arrow sits at the
/// end of the title bar's icons, then a thin divider, then the window
/// buttons; mirrored in Arabic by the bar's row). 28 x 28, rounded, the
/// title-bar hover surface. Available: green arrow; downloading: the arrow
/// in a progress ring (percent in the tooltip); ready: green restart icon,
/// a click restarts; failed: danger arrow, a click tries again; an update
/// that cannot be installed here opens the download page.
pub fn title_bar_button(cx: &App) -> Option<AnyElement> {
    use crate::ui::frame::tok;
    use zrzur_i18n::t;

    let found = pending()?;
    let p = crate::ui::colors(cx);
    let installable = found.installable();
    let stage = if installable { stage() } else { Stage::Waiting };
    let ready_tip = || t("A new version of Zrzur is ready").into_owned();
    let (tip, body): (String, AnyElement) = match &stage {
        Stage::Downloading { done, total } => {
            let pct = total.filter(|t| *t > 0).map(|t| (done * 100 / t).min(100) as u32);
            let tip = match pct {
                Some(n) => format!("{} {n}%", t_updating()),
                None => t_updating(),
            };
            (
                tip,
                gpui::div()
                    .relative()
                    .size(px(28.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(progress_ring(pct.unwrap_or(0), p.success))
                    .child(crate::ui::kit::icon::filled_icon("download-simple", 14., p.success))
                    .into_any_element(),
            )
        }
        Stage::Ready(_) => (
            t("Restart Zrzur to apply your changes").into_owned(),
            crate::ui::kit::icon::filled_icon("arrows-clockwise", 20., p.success).into_any_element(),
        ),
        Stage::Failed => (
            t("The new version could not be checked, so nothing was installed. Try again, or get it from zrzur.com/download.").into_owned(),
            crate::ui::kit::icon::filled_icon("download-simple", 20., p.error).into_any_element(),
        ),
        Stage::Waiting => (ready_tip(), crate::ui::kit::icon::filled_icon("download-simple", 20., p.success).into_any_element()),
    };
    let button = gpui::div()
        .id("titlebar-update")
        .flex_none()
        .size(px(28.))
        .rounded(px(8.))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(|d| d.bg(tok::nav_hover()))
        .tooltip(crate::ui::kit::tooltip::tooltip(tip))
        .child(body)
        .on_click(move |_, _, cx| {
            if !found.installable() {
                // never the unchecked installer itself: the download page
                cx.open_url(DOWNLOAD_PAGE);
                return;
            }
            match self::stage() {
                Stage::Waiting => begin(found.clone(), cx),
                Stage::Failed => {
                    set_stage(Stage::Waiting);
                    begin(found.clone(), cx)
                }
                Stage::Ready(path) => restart(path, cx),
                Stage::Downloading { .. } => {}
            }
        });
    Some(
        crate::ui::kit::hrow()
            .h_full()
            .flex_none()
            .items_center()
            .gap(px(6.))
            .px(px(6.))
            .child(button)
            // the thin divider between the icons and the window buttons
            .child(
                gpui::div()
                    .flex_none()
                    .w(px(1.))
                    .h(px(16.))
                    .rounded(px(1.))
                    .bg(tok::border_soft()),
            )
            .into_any_element(),
    )
}

/// A 24 px ring that fills clockwise from the top with the download,
/// painted in place (a picture per percent would blink while it loads).
fn progress_ring(pct: u32, color: gpui::Hsla) -> AnyElement {
    use gpui::{PathBuilder, point};
    gpui::canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let (cx0, cy0, r) = (12f32, 12f32, 10.5f32);
            let at = |a: f32| {
                let a = a - std::f32::consts::FRAC_PI_2;
                point(
                    bounds.origin.x + px(cx0 + r * a.cos()),
                    bounds.origin.y + px(cy0 + r * a.sin()),
                )
            };
            let arc = |from: f32, to: f32| {
                let steps = (((to - from) / std::f32::consts::TAU) * 64.).ceil().max(1.) as usize;
                let mut path = PathBuilder::stroke(px(2.));
                path.move_to(at(from));
                for k in 1..=steps {
                    path.line_to(at(from + (to - from) * k as f32 / steps as f32));
                }
                path.build().ok()
            };
            let tau = std::f32::consts::TAU;
            if let Some(track) = arc(0., tau) {
                window.paint_path(track, color.opacity(0.25));
            }
            if pct > 0
                && let Some(done) = arc(0., tau * pct.min(100) as f32 / 100.)
            {
                window.paint_path(done, color);
            }
        },
    )
    .size(px(24.))
    .absolute()
    .top(px(2.))
    .left(px(2.))
    .into_any_element()
}

fn t_updating() -> String {
    zrzur_i18n::t("Updating…").into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    const FEED_URL: &str = "https://zrzur.com/desktop/latest.json";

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
        let sha = "060481e95bd9b6a7183a3e32e1758ae8aadb428aedf49554634ca61442a15ad7";
        let body = serde_json::json!({
            "version": "26.6.0",
            "platforms": { "windows-x86_64": { "url": "https://github.com/zrzur/desktop/releases/download/v26.6.0/Zrzur-setup.exe", "sha256": sha, "signature": "c2ln" } }
        });
        let f = read_feed(&body, "26.5.0", FEED_URL).unwrap();
        assert!(f.url.starts_with("https://github.com/zrzur/"));
        assert_eq!(f.sha256.as_deref(), Some(sha));
        assert_eq!(f.signature, Some(SigSource::Inline("c2ln".into())));
        assert!(f.installable());
        // (K35) no signature: never installed from the app
        let unsigned = serde_json::json!({ "version": "99.0.0", "url": "https://zrzur.com/a.exe", "sha256": sha });
        let f = read_feed(&unsigned, "26.5.0", FEED_URL).unwrap();
        assert_eq!(f.signature, None);
        assert!(!f.installable());
        // a signature file only from an allowed host
        let by_url = serde_json::json!({ "version": "99.0.0", "url": "https://zrzur.com/a.exe", "sha256": sha, "signature_url": "https://zrzur.com/a.exe.minisig" });
        assert_eq!(
            read_feed(&by_url, "26.5.0", FEED_URL).unwrap().signature,
            Some(SigSource::Url("https://zrzur.com/a.exe.minisig".into()))
        );
        let evil_sig = serde_json::json!({ "version": "99.0.0", "url": "https://zrzur.com/a.exe", "sha256": sha, "signature_url": "https://evil.example/a.minisig" });
        assert_eq!(
            read_feed(&evil_sig, "26.5.0", FEED_URL).unwrap().signature,
            None
        );
        let evil = serde_json::json!({ "version": "99.0.0", "url": "https://evil.example/x.exe" });
        assert_eq!(
            read_feed(&evil, "26.5.0", FEED_URL).unwrap().url,
            FALLBACK_PAGE
        );
        let evil2 =
            serde_json::json!({ "version": "99.0.0", "url": "https://zrzur.com@evil.example/" });
        assert_eq!(
            read_feed(&evil2, "26.5.0", FEED_URL).unwrap().url,
            FALLBACK_PAGE
        );
        // someone else's GitHub is not Zrzur's
        let evil3 = serde_json::json!({ "version": "99.0.0", "url": "https://github.com/evil/x/releases/a.exe", "sha256": sha });
        assert_eq!(
            read_feed(&evil3, "26.5.0", FEED_URL).unwrap().url,
            FALLBACK_PAGE
        );
        // (secfix) not even through `..`
        let evil4 = serde_json::json!({ "version": "99.0.0", "url": "https://github.com/zrzur/../evil/x.exe", "sha256": sha });
        assert_eq!(
            read_feed(&evil4, "26.5.0", FEED_URL).unwrap().url,
            FALLBACK_PAGE
        );
        let evil5 = serde_json::json!({ "version": "99.0.0", "url": "https://github.com/zrzur/%2e%2e/evil/x.exe", "sha256": sha });
        assert_eq!(
            read_feed(&evil5, "26.5.0", FEED_URL).unwrap().url,
            FALLBACK_PAGE
        );
        // (secfix) a beta is offered to beta builds only
        let beta = serde_json::json!({ "version": "26.6.0-beta.1", "url": "https://zrzur.com/a.exe", "sha256": sha });
        assert!(read_feed(&beta, "26.5.0", FEED_URL).is_none());
        assert!(read_feed(&beta, "26.5.0-beta.3", FEED_URL).is_some());
        // a loopback download only from a loopback feed, on the same origin
        let local = serde_json::json!({ "version": "99.0.0", "url": "http://127.0.0.1:8765/setup.exe", "sha256": sha });
        assert_eq!(
            read_feed(&local, "26.5.0", FEED_URL).unwrap().url,
            FALLBACK_PAGE
        );
        assert_eq!(
            read_feed(&local, "26.5.0", "http://127.0.0.1:8765/latest.json")
                .unwrap()
                .url,
            "http://127.0.0.1:8765/setup.exe"
        );
        assert_eq!(
            read_feed(&local, "26.5.0", "http://127.0.0.1:9999/latest.json")
                .unwrap()
                .url,
            FALLBACK_PAGE
        );
        // a bad hash is no hash: not installed from the app
        let bad = serde_json::json!({ "version": "99.0.0", "url": "https://zrzur.com/a.exe", "sha256": "abc" });
        assert!(!read_feed(&bad, "26.5.0", FEED_URL).unwrap().installable());
        assert!(
            read_feed(
                &serde_json::json!({ "version": "26.4.0" }),
                "26.5.0",
                FEED_URL
            )
            .is_none()
        );
    }

    #[test]
    fn loopback() {
        assert!(is_loopback_http("http://127.0.0.1:8765/latest.json"));
        assert!(is_loopback_http("http://localhost/x"));
        assert!(is_loopback_http("http://[::1]:80/x"));
        assert!(!is_loopback_http("http://127.0.0.1.evil.example/x"));
        assert!(!is_loopback_http("http://evil@127.0.0.1/x"));
        assert!(!is_loopback_http("https://127.0.0.1/x"));
    }
}

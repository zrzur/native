//! Saving a message's file, as the web desktop app does
//! (`repos/desktop/src-tauri/src/window.rs` `on_download` /
//! `download_place`): no dialog, straight into the Downloads folder under
//! a name not taken yet ("clip.mp4", then "clip (1).mp4" …), and a notice
//! "Downloaded" + the name when it is done (the shell's own string, seven
//! languages, `pages/strings.json`).
//!
//! - Only from Zrzur's own file server or its media proxy: anything else
//!   goes through the link warning to the browser, like any link.
//! - Streamed to disk chunk by chunk (`<name>.part`, renamed when complete),
//!   never held whole in memory.
//! - The buttons show how far it is ([`progress`]); a second press while it
//!   runs does nothing.

use std::collections::HashMap;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::Duration;

use gpui::{App, AppContext as _, Window};
use parking_lot::Mutex;
use url::Url;
use zrzur_i18n::t;

/// Downloads running, by URL: (bytes so far, bytes in all; 0 = unknown)
static RUNNING: Mutex<Option<HashMap<String, (u64, u64)>>> = Mutex::new(None);

/// How far the download of `url` is (0..1; `Some(0.0)` when the size is not
/// known yet), `None` when none runs
pub fn progress(url: &str) -> Option<f32> {
    RUNNING.lock().as_ref()?.get(url).map(|&(got, all)| {
        if all > 0 {
            (got as f64 / all as f64).clamp(0.0, 1.0) as f32
        } else {
            0.0
        }
    })
}

/// "Downloaded" in the app's language (the desktop shell's own word)
fn downloaded_word() -> &'static str {
    match zrzur_i18n::locale().code() {
        "ar" => "اكتمل التنزيل",
        "de" => "Heruntergeladen",
        "fr" => "Téléchargé",
        "es" => "Descargado",
        "ru" => "Загружено",
        "zh-Hans" => "已下载",
        _ => "Downloaded",
    }
}

/// The file server's and the media proxy's addresses
fn own_hosts(cx: &App) -> Vec<String> {
    let Some(state) = crate::ui::link_open::app_state(cx) else {
        return Vec::new();
    };
    let s = state.read(cx);
    let Some(config) = s.config.as_ref() else {
        return Vec::new();
    };
    [config.files_url(), config.proxy_url()]
        .into_iter()
        .flatten()
        .collect()
}

fn same_origin(a: &str, b: &str) -> bool {
    match (Url::parse(a), Url::parse(b)) {
        (Ok(a), Ok(b)) => a.origin() == b.origin(),
        _ => false,
    }
}

/// The Downloads folder (the home folder's `Downloads` when the system
/// names none)
fn downloads_dir() -> PathBuf {
    dirs::download_dir()
        .or_else(|| dirs::home_dir().map(|h| h.join("Downloads")))
        .unwrap_or_else(std::env::temp_dir)
}

/// Largest file saved (the file server's own limits are far below)
const MAX_DOWNLOAD: u64 = 4 << 30;

/// `download_place`: only a name (never a folder from the server), made
/// safe (`zrzur_logic::common::file_name`), numbered when taken; the file
/// is created here, never over one already there
pub fn place(dir: &Path, name: &str) -> std::io::Result<(PathBuf, std::fs::File)> {
    zrzur_logic::common::file_name::create_unique(dir, name, "download")
}

/// Save the file at `url` (Zrzur's own file host) as `name` in Downloads
pub fn start(url: String, name: String, window: &mut Window, cx: &mut App) {
    if !own_hosts(cx).iter().any(|h| same_origin(h, &url)) {
        // not ours: a link like any other (warning, then the browser)
        crate::ui::link_open::open_user_link(&url, &url, window, cx);
        return;
    }
    {
        let mut g = RUNNING.lock();
        let m = g.get_or_insert_with(HashMap::new);
        if m.contains_key(&url) {
            return;
        }
        m.insert(url.clone(), (0, 0));
    }
    let handle = window.window_handle();
    let key = url.clone();
    let task = crate::runtime::run(save(url, name));
    // the buttons' progress: redraw while anything downloads
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor()
                .timer(Duration::from_millis(200))
                .await;
            let more = cx.update(|cx| {
                cx.refresh_windows();
                RUNNING.lock().as_ref().is_some_and(|m| !m.is_empty())
            });
            if !more {
                break;
            }
        }
    })
    .detach();
    cx.spawn(async move |cx| {
        let result = match task.await {
            Ok(r) => r,
            Err(e) => Err(e),
        };
        if let Some(m) = RUNNING.lock().as_mut() {
            m.remove(&key);
        }
        let text = match &result {
            Ok(path) => {
                let file = path
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();
                log::info!("media: downloaded to {}", path.display());
                (format!("{}:", downloaded_word()), Some(file))
            }
            Err(e) => {
                log::info!("media: download failed: {e:#}");
                (t("Something went wrong.").into_owned(), None)
            }
        };
        let _ = handle.update(cx, |_, window, cx| {
            // (lane rtlfix) the word in the interface's direction, the file name
            // isolated in its own: "اكتمل التنزيل: report.pdf" reads right
            // (lane motion) the app's one toast (kit/snackbar.rs)
            let _ = window;
            let (word, file) = text;
            let note = crate::ui::kit::snackbar::SnackbarItem::new(word.clone()).closeable();
            let note = match file {
                None => note,
                Some(file) => note.content(move || {
                    use gpui::{IntoElement as _, ParentElement as _, Styled as _};
                    crate::ui::kit::hrow()
                        .min_w_0()
                        .gap(gpui::px(4.))
                        .child(
                            gpui::div()
                                .flex_none()
                                .child(crate::ui::dir_text::says_line(&word)),
                        )
                        .child(
                            gpui::div()
                                .min_w_0()
                                .truncate()
                                .child(crate::ui::dir_text::auto_one(&file)),
                        )
                        .into_any_element()
                }),
            };
            crate::ui::kit::snackbar::Snackbars::show(note, cx);
        });
    })
    .detach();
}

/// The download itself (on the app's runtime): chunk by chunk into
/// `<name>.part`, renamed to a free name in Downloads when complete
async fn save(url: String, name: String) -> anyhow::Result<PathBuf> {
    let dir = downloads_dir();
    std::fs::create_dir_all(&dir)?;
    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        // a redirect may only lead to the same origin (checked per hop)
        .redirect(zrzur_core::net_policy::same_origin_redirects())
        .build()?;
    let mut resp = client.get(&url).send().await?.error_for_status()?;
    if !same_origin(resp.url().as_str(), &url) {
        anyhow::bail!("the file server sent the download elsewhere");
    }
    let total = resp.content_length().unwrap_or(0);
    if total > MAX_DOWNLOAD {
        anyhow::bail!("the file is too large");
    }
    if let Some(m) = RUNNING.lock().as_mut()
        && let Some(e) = m.get_mut(&url)
    {
        e.1 = total;
    }
    let (part, part_file) = place(&dir, &format!("{name}.part"))?;
    let result: anyhow::Result<()> = async {
        let mut out = std::io::BufWriter::with_capacity(256 << 10, part_file);
        let mut got = 0u64;
        while let Some(chunk) = resp.chunk().await? {
            got += chunk.len() as u64;
            if got > MAX_DOWNLOAD {
                anyhow::bail!("the file is too large");
            }
            out.write_all(&chunk)?;
            if let Some(m) = RUNNING.lock().as_mut()
                && let Some(e) = m.get_mut(&url)
            {
                e.0 = got;
            }
        }
        out.flush()?;
        if total > 0 && got != total {
            anyhow::bail!("the download stopped at {got} of {total} bytes");
        }
        Ok(())
    }
    .await;
    if let Err(e) = result {
        let _ = std::fs::remove_file(&part);
        return Err(e);
    }
    // the free name is taken now (created empty, so nothing else can take
    // it), then the finished file moves onto it
    let path = match place(&dir, &name) {
        Ok((path, file)) => {
            drop(file);
            path
        }
        Err(e) => {
            let _ = std::fs::remove_file(&part);
            return Err(e.into());
        }
    };
    if let Err(e) = std::fs::rename(&part, &path) {
        let _ = std::fs::remove_file(&part);
        let _ = std::fs::remove_file(&path);
        return Err(e.into());
    }
    // Windows asks before running it, as for a browser's download
    if let Err(e) = zrzur_logic::common::file_name::mark_from_internet(&path) {
        log::info!("media: could not mark the download: {e}");
    }
    Ok(path)
}

/// The download button (`FileInfo.tsx`'s toolbar `IconButton`, the voice
/// row's `z-voice-download`, the video's own): the icon, or how far the
/// download is while it runs
pub fn button(
    id: gpui::SharedString,
    url: String,
    name: String,
    box_size: f32,
    icon_size: f32,
    color: gpui::Hsla,
) -> gpui::AnyElement {
    use gpui::prelude::FluentBuilder as _;
    use gpui::{
        InteractiveElement as _, IntoElement as _, ParentElement as _,
        StatefulInteractiveElement as _, Styled as _, div, px,
    };
    let running = progress(&url);
    let hover_bg = crate::ui::chat::tokens::rgba(134, 143, 190, 0.16);
    let tip = zrzur_i18n::t("Download").into_owned();
    div()
        .id(id)
        .flex_none()
        .size(px(box_size))
        .rounded(px((box_size / 4.).max(4.))) // (lane buttons) no icon in a circle
        .flex()
        .items_center()
        .justify_center()
        .hover(move |d| d.bg(hover_bg))
        .cursor_pointer()
        .text_color(color)
        .when_some(running, |d, share| {
            d.child(
                div()
                    .text_size(px(10.))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(format!("{}%", (share * 100.0).floor() as u32)),
            )
        })
        .when(running.is_none(), |d| {
            d.child(crate::ui::menus::icons::icon(
                "download-simple",
                icon_size,
                color,
            ))
        })
        .tooltip(crate::ui::kit::tooltip::tooltip(tip))
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            start(url.clone(), name.clone(), window, cx)
        })
        .into_any_element()
}

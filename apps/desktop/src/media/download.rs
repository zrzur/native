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
    [config.files_url(), config.proxy_url()].into_iter().flatten().collect()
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

/// `download_place`: only a name (never a folder from the server), with
/// reserved characters replaced, numbered when taken
pub fn place(dir: &Path, name: &str) -> PathBuf {
    let name: String = name
        .chars()
        .map(|c| {
            if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    let name = name.trim().trim_matches('.').to_owned();
    let name = if name.is_empty() { "download".to_owned() } else { name };
    let path = Path::new(&name);
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or(name.clone());
    let ext = path
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    let mut candidate = dir.join(&name);
    let mut n = 1;
    while candidate.exists() && n < 1000 {
        candidate = dir.join(format!("{stem} ({n}){ext}"));
        n += 1;
    }
    candidate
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
            cx.background_executor().timer(Duration::from_millis(200)).await;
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
            use gpui_component::WindowExt as _;
            // (lane rtlfix) the word in the interface's direction, the file name
            // isolated in its own: "اكتمل التنزيل: report.pdf" reads right
            let (word, file) = text;
            let note = match file {
                None => gpui_component::notification::Notification::new().message(word),
                Some(file) => gpui_component::notification::Notification::new().content(move |_, _, _| {
                    use gpui::{IntoElement as _, ParentElement as _, Styled as _};
                    crate::ui::kit::hrow()
                        .min_w_0()
                        .gap(gpui::px(4.))
                        .child(gpui::div().flex_none().child(crate::ui::dir_text::says_line(&word)))
                        .child(gpui::div().min_w_0().truncate().child(crate::ui::dir_text::auto_one(&file)))
                        .into_any_element()
                }),
            };
            window.push_notification(note, cx);
            cx.refresh_windows();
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
        .build()?;
    let mut resp = client.get(&url).send().await?.error_for_status()?;
    // a redirect may only lead to the same host
    if !same_origin(resp.url().as_str(), &url) {
        anyhow::bail!("the file server sent the download elsewhere");
    }
    let total = resp.content_length().unwrap_or(0);
    if let Some(m) = RUNNING.lock().as_mut()
        && let Some(e) = m.get_mut(&url)
    {
        e.1 = total;
    }
    let part = place(&dir, &format!("{name}.part"));
    let result: anyhow::Result<()> = async {
        let mut out = std::io::BufWriter::with_capacity(256 << 10, std::fs::File::create(&part)?);
        let mut got = 0u64;
        while let Some(chunk) = resp.chunk().await? {
            out.write_all(&chunk)?;
            got += chunk.len() as u64;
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
    // the free name is chosen now (another file may have taken it meanwhile)
    let path = place(&dir, &name);
    std::fs::rename(&part, &path)?;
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
        InteractiveElement as _, IntoElement as _, ParentElement as _, StatefulInteractiveElement as _, Styled as _,
        div, px,
    };
    let running = progress(&url);
    let hover_bg = crate::ui::chat::tokens::rgba(134, 143, 190, 0.16);
    let tip = zrzur_i18n::t("Download").into_owned();
    div()
        .id(id)
        .flex_none()
        .size(px(box_size))
        .rounded_full()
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
            d.child(crate::ui::menus::icons::icon("download-simple", icon_size, color))
        })
        .tooltip(crate::ui::kit::tooltip::tooltip(tip))
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            start(url.clone(), name.clone(), window, cx)
        })
        .into_any_element()
}

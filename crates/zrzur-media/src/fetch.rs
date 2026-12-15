//! A URL is fetched to a temp file before it plays: seeking is then exact
//! and free, and `buffered` is simply the part downloaded. The file is
//! deleted when the player goes.

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use anyhow::{Context as _, Result, bail};
use futures_util::StreamExt as _;

/// Largest file fetched (attachments are far smaller)
pub(crate) const MAX_BYTES: u64 = 1 << 30;

/// A downloaded file, removed on drop
pub struct TempFile(PathBuf);

impl TempFile {
    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// The extension Media Foundation needs to pick its reader: from the
/// content type, else from the URL's path, else none.
pub fn extension(content_type: Option<&str>, url: &str) -> &'static str {
    let ct = content_type
        .unwrap_or("")
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    let by_type = match ct.as_str() {
        "video/mp4" => "mp4",
        "video/webm" | "audio/webm" => "webm",
        "video/quicktime" => "mov",
        "video/x-matroska" => "mkv",
        "audio/mpeg" | "audio/mp3" => "mp3",
        "audio/ogg" | "audio/opus" | "application/ogg" => "ogg",
        "audio/wav" | "audio/x-wav" | "audio/wave" | "audio/vnd.wave" => "wav",
        "audio/mp4" | "audio/x-m4a" | "audio/aac" => "m4a",
        "audio/flac" | "audio/x-flac" => "flac",
        _ => "",
    };
    if !by_type.is_empty() {
        return by_type;
    }
    let path = url.split(['?', '#']).next().unwrap_or("");
    let last = path.rsplit('/').next().unwrap_or("");
    match last.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()) {
        Some(e) => match e.as_str() {
            "mp4" => "mp4",
            "m4v" => "mp4",
            "webm" => "webm",
            "mov" => "mov",
            "mkv" => "mkv",
            "mp3" => "mp3",
            "ogg" | "oga" | "opus" => "ogg",
            "wav" => "wav",
            "m4a" | "aac" => "m4a",
            "flac" => "flac",
            _ => "",
        },
        None => "",
    }
}

/// A new temp file name for `url` (its extension kept)
pub(crate) fn temp_path_for(url: &str) -> PathBuf {
    temp_path(extension(None, url))
}

fn temp_path(ext: &str) -> PathBuf {
    static N: AtomicU64 = AtomicU64::new(0);
    let dir = std::env::temp_dir().join("zrzur-media");
    let _ = std::fs::create_dir_all(&dir);
    let n = N.fetch_add(1, Ordering::Relaxed);
    if n == 0 {
        sweep(&dir);
    }
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let name = format!("{}-{t:x}-{n}", std::process::id());
    dir.join(if ext.is_empty() {
        name
    } else {
        format!("{name}.{ext}")
    })
}

/// Files an earlier run left (it ended without dropping its players):
/// anything not of this process and older than an hour goes
fn sweep(dir: &Path) {
    let me = format!("{}-", std::process::id());
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let old = e
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|d| d.as_secs() > 3600);
        if old && !e.file_name().to_string_lossy().starts_with(&me) {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// Fetch `url`; `progress(0..1)` as it comes; `cancelled()` stops it.
pub fn download(
    url: &str,
    progress: &dyn Fn(f64),
    cancelled: &dyn Fn() -> bool,
) -> Result<TempFile> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    rt.block_on(async {
        let client = reqwest::Client::builder().build()?;
        let resp = client.get(url).send().await?.error_for_status()?;
        let total = resp.content_length().unwrap_or(0);
        if total > MAX_BYTES {
            bail!("file too large");
        }
        let ct = resp
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned);
        let file = TempFile(temp_path(extension(ct.as_deref(), url)));
        let mut out =
            std::io::BufWriter::new(std::fs::File::create(file.path()).context("temp file")?);
        let mut got = 0u64;
        let mut stream = resp.bytes_stream();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk?;
            got += chunk.len() as u64;
            if got > MAX_BYTES {
                bail!("file too large");
            }
            out.write_all(&chunk)?;
            if total > 0 {
                progress((got as f64 / total as f64).min(1.0));
            }
            if cancelled() {
                bail!("cancelled");
            }
        }
        out.flush()?;
        progress(1.0);
        Ok(file)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extensions() {
        assert_eq!(extension(Some("video/mp4"), "http://x/a"), "mp4");
        assert_eq!(
            extension(Some("audio/ogg; codecs=opus"), "http://x/a"),
            "ogg"
        );
        assert_eq!(
            extension(None, "http://x/attachments/abc/voice.M4A?x=1"),
            "m4a"
        );
        assert_eq!(
            extension(Some("application/octet-stream"), "http://x/a"),
            ""
        );
    }
}

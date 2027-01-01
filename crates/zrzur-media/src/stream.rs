//! Progressive playback of a URL: one download into a temp file that both
//! of a player's readers (sound, picture) read from through a byte stream
//! of our own, while it arrives. Playing starts once the file's header and
//! first samples are in (about a second), not after the whole file.
//!
//! - The download runs ahead of the furthest read by [`AHEAD`] and then
//!   waits (a paused or poster-only video does not fetch the whole file);
//!   when it waits long the connection is let go, and a new range request
//!   picks up where it stopped.
//! - A read far past the download (an mp4 whose index is at its end, or a
//!   seek ahead) fetches that part with a range request of its own.
//! - A read waits until its bytes are there; a failed download fails it.
//! - The temp file is deleted when the last user goes.

use std::fs::File;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use anyhow::{Result, anyhow, bail};
use futures_util::StreamExt as _;
use parking_lot::{Condvar, Mutex};

/// Fetched ahead of the furthest read while playing
pub const AHEAD: u64 = 8 << 20;
/// ... and before (a poster, the duration)
pub const POSTER_AHEAD: u64 = 512 << 10;
/// A read this far past the download fetches its own range
const JUMP: u64 = 1 << 20;
/// Size of such a range fetch
const SIDE: u64 = 2 << 20;

pub struct Inner {
    url: String,
    path: PathBuf,
    file: File,
    /// total size; 0 until the first answer
    len: AtomicU64,
    /// the sequential download got this far
    cursor: AtomicU64,
    /// the furthest byte asked for
    wanted: AtomicU64,
    /// how far ahead of it to fetch (small for a poster, more when playing)
    ahead: AtomicU64,
    /// byte ranges in the file, sorted, merged
    have: Mutex<Vec<(u64, u64)>>,
    cv: Condvar,
    failed: AtomicBool,
    cancel: AtomicBool,
    pub content_type: Mutex<Option<String>>,
    /// the complete file under a name with its extension (see `complete`)
    whole: Mutex<Option<PathBuf>>,
}

impl Drop for Inner {
    fn drop(&mut self) {
        if let Some(w) = self.whole.lock().take() {
            let _ = std::fs::remove_file(w);
        }
        let _ = std::fs::remove_file(&self.path);
    }
}

/// The owner's handle: dropping it stops the download (threads that still
/// hold the inner part end at their next step)
pub struct Download {
    pub inner: Arc<Inner>,
}

impl Drop for Download {
    fn drop(&mut self) {
        self.inner.cancel.store(true, Ordering::Relaxed);
        self.inner.cv.notify_all();
    }
}

fn add_range(v: &mut Vec<(u64, u64)>, a: u64, b: u64) {
    if a >= b {
        return;
    }
    v.push((a, b));
    v.sort_unstable();
    let mut out: Vec<(u64, u64)> = Vec::with_capacity(v.len());
    for &(s, e) in v.iter() {
        match out.last_mut() {
            Some(last) if s <= last.1 => last.1 = last.1.max(e),
            _ => out.push((s, e)),
        }
    }
    *v = out;
}

fn covered(v: &[(u64, u64)], a: u64, b: u64) -> bool {
    v.iter().any(|&(s, e)| s <= a && b <= e)
}

/// ZRZUR_MEDIA_THROTTLE_KBPS: download no faster (tests only)
fn throttle() -> Option<f64> {
    std::env::var("ZRZUR_MEDIA_THROTTLE_KBPS")
        .ok()?
        .parse()
        .ok()
        .filter(|k: &f64| *k > 0.0)
}

/// One HTTP client for every download. Building one loads the system's
/// root certificates (measured: tens of ms on Windows, up to seconds on
/// Linux while the app starts), which every poster paid before its first
/// byte. No idle pool: each download runs on its own short-lived runtime,
/// and a pooled connection dies with the runtime that opened it.
pub(crate) fn client() -> Result<reqwest::Client> {
    static CLIENT: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
    if let Some(c) = CLIENT.get() {
        return Ok(c.clone());
    }
    let t = std::time::Instant::now();
    let c = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .pool_max_idle_per_host(0)
        .redirect(same_origin_redirects())
        .build()?;
    log::debug!("media: HTTP client made in {} ms", t.elapsed().as_millis());
    Ok(CLIENT.get_or_init(|| c).clone())
}

/// A redirect is followed only on the origin the request started on (the
/// file server's own `/original` → `/<name>`); another site stops it.
pub(crate) fn redirect_allowed(first: &reqwest::Url, next: &reqwest::Url) -> bool {
    first.origin() == next.origin()
}

fn same_origin_redirects() -> reqwest::redirect::Policy {
    reqwest::redirect::Policy::custom(|attempt| {
        let allowed = attempt
            .previous()
            .first()
            .is_some_and(|first| redirect_allowed(first, attempt.url()));
        if attempt.previous().len() > 10 {
            attempt.error("too many redirects")
        } else if allowed {
            attempt.follow()
        } else {
            attempt.error("redirect to another site refused")
        }
    })
}

/// Where a URL ended up after redirects (the file server answers
/// `/attachments/<id>/original` with a 308 to `/attachments/<id>/<name>`):
/// followed once, then every request (the download, its range fetches, a
/// poster opened again, a waveform) goes straight there. Same origin only.
static TARGETS: Mutex<Option<std::collections::HashMap<String, String>>> = Mutex::new(None);

/// The URL to ask for `url` (its redirect target once known)
pub(crate) fn target(url: &str) -> String {
    TARGETS
        .lock()
        .as_ref()
        .and_then(|m| m.get(url).cloned())
        .unwrap_or_else(|| url.to_owned())
}

/// Note where `url` was redirected to (the response's final URL)
pub(crate) fn remember(url: &str, resp: &reqwest::Response) {
    let fin = resp.url();
    if fin.as_str() == url {
        return;
    }
    let same_origin = reqwest::Url::parse(url).is_ok_and(|u| u.origin() == fin.origin());
    if same_origin {
        let mut g = TARGETS.lock();
        let m = g.get_or_insert_with(std::collections::HashMap::new);
        if m.len() > 4096 {
            m.clear();
        }
        if m.get(url).map(String::as_str) != Some(fin.as_str()) {
            log::debug!("media: a redirect noted, asked directly from now on");
            m.insert(url.to_owned(), fin.to_string());
        }
    }
}

/// Make the HTTP client now (off the UI thread), so the first poster does
/// not wait for it
pub fn warm_up() {
    let _ = std::thread::Builder::new()
        .name("media-warm".into())
        .spawn(|| {
            let _ = client();
        });
}

fn runtime() -> Result<tokio::runtime::Runtime> {
    Ok(tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?)
}

/// The total from `Content-Range: bytes a-b/total` or the length
fn total_of(resp: &reqwest::Response) -> u64 {
    if let Some(cr) = resp
        .headers()
        .get(reqwest::header::CONTENT_RANGE)
        .and_then(|v| v.to_str().ok())
        && let Some(t) = cr.rsplit('/').next().and_then(|t| t.parse().ok())
    {
        return t;
    }
    resp.content_length().unwrap_or(0)
}

impl Download {
    /// Start fetching `url`; returns once the server answered (size known)
    pub fn start(url: &str) -> Result<Download> {
        let path = crate::fetch::temp_path_for(url);
        let file = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(true)
            .open(&path)?;
        let inner = Arc::new(Inner {
            url: url.to_owned(),
            path,
            file,
            len: AtomicU64::new(0),
            cursor: AtomicU64::new(0),
            wanted: AtomicU64::new(0),
            ahead: AtomicU64::new(POSTER_AHEAD),
            have: Mutex::new(Vec::new()),
            cv: Condvar::new(),
            failed: AtomicBool::new(false),
            cancel: AtomicBool::new(false),
            content_type: Mutex::new(None),
            whole: Mutex::new(None),
        });
        let i2 = inner.clone();
        let (tx, rx) = std::sync::mpsc::channel::<Result<(), String>>();
        let asked = std::time::Instant::now();
        std::thread::Builder::new()
            .name("media-fetch".into())
            .spawn(move || {
                crate::raise_priority();
                let r = sequential(&i2, &tx);
                if let Err(e) = r {
                    if !i2.cancel.load(Ordering::Relaxed) {
                        log::info!("media: download: {e:#}");
                    }
                    i2.failed.store(true, Ordering::Relaxed);
                    let _ = tx.send(Err(format!("{e:#}")));
                }
                i2.cv.notify_all();
            })?;
        match rx.recv_timeout(Duration::from_secs(30)) {
            Ok(Ok(())) => {
                log::debug!(
                    "media: the file server answered in {} ms",
                    asked.elapsed().as_millis()
                );
                // room in the temp folder for it (idle players' files go)
                crate::make_room(inner.len.load(Ordering::Relaxed));
                Ok(Download { inner })
            }
            Ok(Err(e)) => Err(anyhow!(e)),
            Err(_) => Err(anyhow!("no answer from the file server")),
        }
    }

    /// A name with the file's extension, for Media Foundation's choice of
    /// reader
    #[allow(dead_code)]
    pub fn hint(&self) -> String {
        let ext =
            crate::fetch::extension(self.inner.content_type.lock().as_deref(), &self.inner.url);
        if ext.is_empty() {
            "media".into()
        } else {
            format!("media.{ext}")
        }
    }
}

/// The sequential download: from where it stopped, up to AHEAD past the
/// furthest read, again and again
fn sequential(i: &Arc<Inner>, ready: &std::sync::mpsc::Sender<Result<(), String>>) -> Result<()> {
    let rt = runtime()?;
    let client = client()?;
    let mut told = false;
    let mut fails = 0u32;
    loop {
        if i.cancel.load(Ordering::Relaxed) {
            return Ok(());
        }
        let len = i.len.load(Ordering::Relaxed);
        let from = i.cursor.load(Ordering::Relaxed);
        if len > 0 && from >= len {
            return Ok(());
        }
        // wait for demand
        {
            let mut g = i.have.lock();
            while told
                && !i.cancel.load(Ordering::Relaxed)
                && from
                    >= i.wanted
                        .load(Ordering::Relaxed)
                        .saturating_add(i.ahead.load(Ordering::Relaxed))
            {
                i.cv.wait(&mut g);
            }
        }
        if i.cancel.load(Ordering::Relaxed) {
            return Ok(());
        }
        let r: Result<()> = rt.block_on(async {
            let mut req = client.get(target(&i.url));
            if from > 0 {
                req = req.header(reqwest::header::RANGE, format!("bytes={from}-"));
            }
            let resp = req.send().await?.error_for_status()?;
            remember(&i.url, &resp);
            if from > 0 && resp.status() != reqwest::StatusCode::PARTIAL_CONTENT {
                bail!("the file server does not resume");
            }
            let total = total_of(&resp);
            if total > crate::fetch::MAX_BYTES {
                bail!("file too large");
            }
            if !told {
                i.len.store(total, Ordering::Relaxed);
                let ct = resp
                    .headers()
                    .get(reqwest::header::CONTENT_TYPE)
                    .and_then(|v| v.to_str().ok())
                    .map(str::to_owned);
                *i.content_type.lock() = ct;
                told = true;
                let _ = ready.send(Ok(()));
            }
            let mut at = from;
            let mut stream = resp.bytes_stream();
            while let Some(chunk) = stream.next().await {
                let chunk = chunk?;
                if let Some(kbps) = throttle() {
                    // testing a slow line: ZRZUR_MEDIA_THROTTLE_KBPS
                    std::thread::sleep(Duration::from_secs_f64(
                        chunk.len() as f64 / (kbps * 1000.0 / 8.0),
                    ));
                }
                write_at(&i.file, at, &chunk)?;
                let end = at + chunk.len() as u64;
                add_range(&mut i.have.lock(), at, end);
                at = end;
                i.cursor.store(at, Ordering::Relaxed);
                i.cv.notify_all();
                if i.cancel.load(Ordering::Relaxed) {
                    return Ok(());
                }
                // far enough ahead: let the connection go until asked
                if at
                    >= i.wanted
                        .load(Ordering::Relaxed)
                        .saturating_add(2 * i.ahead.load(Ordering::Relaxed))
                {
                    break;
                }
            }
            Ok(())
        });
        if let Err(e) = r {
            // a dropped connection: pick up again a few times
            fails += 1;
            if !told || fails > 3 {
                return Err(e);
            }
            log::debug!("media: download broke ({e:#}), again");
            std::thread::sleep(Duration::from_millis(500 * fails as u64));
            continue;
        }
        fails = 0;
        if i.len.load(Ordering::Relaxed) == 0 {
            // no size given: the stream ended, so that was all of it
            i.len
                .store(i.cursor.load(Ordering::Relaxed), Ordering::Relaxed);
            i.cv.notify_all();
            return Ok(());
        }
    }
}

#[cfg(windows)]
fn write_at(f: &File, at: u64, data: &[u8]) -> Result<()> {
    use std::os::windows::fs::FileExt;
    let mut done = 0;
    while done < data.len() {
        done += f.seek_write(&data[done..], at + done as u64)?;
    }
    Ok(())
}

#[cfg(windows)]
fn read_at(f: &File, at: u64, buf: &mut [u8]) -> Result<usize> {
    use std::os::windows::fs::FileExt;
    let mut done = 0;
    while done < buf.len() {
        let n = f.seek_read(&mut buf[done..], at + done as u64)?;
        if n == 0 {
            break;
        }
        done += n;
    }
    Ok(done)
}

#[cfg(unix)]
fn write_at(f: &File, at: u64, data: &[u8]) -> Result<()> {
    use std::os::unix::fs::FileExt;
    f.write_all_at(data, at)?;
    Ok(())
}

#[cfg(unix)]
fn read_at(f: &File, at: u64, buf: &mut [u8]) -> Result<usize> {
    use std::os::unix::fs::FileExt;
    let mut done = 0;
    while done < buf.len() {
        let n = f.read_at(&mut buf[done..], at + done as u64)?;
        if n == 0 {
            break;
        }
        done += n;
    }
    Ok(done)
}

#[cfg(not(any(windows, unix)))]
fn write_at(_: &File, _: u64, _: &[u8]) -> Result<()> {
    bail!("not supported")
}

#[cfg(not(any(windows, unix)))]
fn read_at(_: &File, _: u64, _: &mut [u8]) -> Result<usize> {
    bail!("not supported")
}

impl Inner {
    /// The complete file's path, once `complete` made it
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn whole_path(&self) -> Option<String> {
        self.whole
            .lock()
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned())
    }

    /// Fetch all of it and give it a name with its extension (a second
    /// name of the same file, no copy) for readers that only open files
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn complete(&self, cancelled: &dyn Fn() -> bool) -> Result<String> {
        if let Some(p) = self.whole_path() {
            return Ok(p);
        }
        self.set_ahead(u64::MAX / 4);
        let len = self.len()?;
        loop {
            if covered(&self.have.lock(), 0, len) {
                break;
            }
            if self.failed.load(Ordering::Relaxed) || cancelled() {
                bail!("download failed");
            }
            let mut g = self.have.lock();
            self.cv.wait_for(&mut g, Duration::from_millis(100));
        }
        let ext = crate::fetch::extension(self.content_type.lock().as_deref(), &self.url);
        let stem = self
            .path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let whole = self.path.with_file_name(format!(
            "{stem}-whole.{}",
            if ext.is_empty() { "bin" } else { ext }
        ));
        let _ = std::fs::remove_file(&whole);
        if std::fs::hard_link(&self.path, &whole).is_err() {
            std::fs::copy(&self.path, &whole)?;
        }
        let p = whole.to_string_lossy().into_owned();
        *self.whole.lock() = Some(whole);
        Ok(p)
    }

    /// The temp file
    pub fn path(&self) -> &std::path::Path {
        &self.path
    }

    /// Fetch further ahead (playing) or less (a poster)
    pub fn set_ahead(&self, bytes: u64) {
        if self.ahead.swap(bytes, Ordering::Relaxed) != bytes {
            self.cv.notify_all();
        }
    }

    /// 0..1 of the file in from its start
    pub fn buffered(&self) -> f64 {
        let len = self.len.load(Ordering::Relaxed);
        if len == 0 {
            0.0
        } else {
            self.cursor.load(Ordering::Relaxed) as f64 / len as f64
        }
    }

    pub fn len(&self) -> Result<u64> {
        let mut g = self.have.lock();
        loop {
            let l = self.len.load(Ordering::Relaxed);
            if l > 0 {
                return Ok(l);
            }
            if self.failed.load(Ordering::Relaxed) || self.cancel.load(Ordering::Relaxed) {
                bail!("download failed");
            }
            self.cv.wait_for(&mut g, Duration::from_millis(200));
        }
    }

    /// Fetch [a, b) with a range request of its own (a far jump)
    fn side_fetch(&self, a: u64, b: u64) -> Result<()> {
        let rt = runtime()?;
        let client = client()?;
        rt.block_on(async {
            let resp = client
                .get(target(&self.url))
                .header(reqwest::header::RANGE, format!("bytes={a}-{}", b - 1))
                .send()
                .await?
                .error_for_status()?;
            if resp.status() != reqwest::StatusCode::PARTIAL_CONTENT {
                bail!("no ranges");
            }
            let mut at = a;
            let mut stream = resp.bytes_stream();
            while let Some(chunk) = stream.next().await {
                let chunk = chunk?;
                let take = chunk.len().min((b - at) as usize);
                write_at(&self.file, at, &chunk[..take])?;
                add_range(&mut self.have.lock(), at, at + take as u64);
                at += take as u64;
                self.cv.notify_all();
                if at >= b || self.cancel.load(Ordering::Relaxed) {
                    break;
                }
            }
            Ok(())
        })
    }

    /// Whether [pos, pos+n) (cut at the end) is in already
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn ready(&self, pos: u64, n: u64) -> bool {
        let len = self.len.load(Ordering::Relaxed);
        if len == 0 {
            return false;
        }
        let end = (pos + n).min(len);
        pos >= end || covered(&self.have.lock(), pos, end)
    }

    /// Read at `pos`, waiting for the bytes; fewer only at the end
    pub fn read_at(&self, pos: u64, buf: &mut [u8], stop: &AtomicBool) -> Result<usize> {
        let end = self.wait(pos, buf.len() as u64, stop)?;
        if pos >= end {
            return Ok(0);
        }
        let n = (end - pos) as usize;
        read_at(&self.file, pos, &mut buf[..n])
    }

    /// Wait until [pos, pos+n) is in (cut at the end); returns its end.
    /// `stop`: the reader closed meanwhile
    pub fn wait(&self, pos: u64, n: u64, stop: &AtomicBool) -> Result<u64> {
        let len = loop {
            if stop.load(Ordering::Relaxed) {
                bail!("closed");
            }
            let l = self.len.load(Ordering::Relaxed);
            if l > 0 {
                break l;
            }
            if self.failed.load(Ordering::Relaxed) || self.cancel.load(Ordering::Relaxed) {
                bail!("download failed");
            }
            let mut g = self.have.lock();
            self.cv.wait_for(&mut g, Duration::from_millis(100));
        };
        if pos >= len || n == 0 {
            return Ok(pos.min(len));
        }
        let end = (pos + n).min(len);
        // the download follows the reads near it (a far read, such as an
        // mp4's index at the end, is fetched on its own and does not pull
        // the whole file in)
        if end > self.wanted.load(Ordering::Relaxed)
            && pos < self.cursor.load(Ordering::Relaxed) + JUMP
        {
            self.wanted.store(end, Ordering::Relaxed);
            self.cv.notify_all();
        }
        let mut side_tried = false;
        loop {
            {
                let mut g = self.have.lock();
                if covered(&g, pos, end) {
                    return Ok(end);
                }
                if self.failed.load(Ordering::Relaxed) || self.cancel.load(Ordering::Relaxed) {
                    bail!("download failed");
                }
                if stop.load(Ordering::Relaxed) {
                    bail!("closed");
                }
                let cursor = self.cursor.load(Ordering::Relaxed);
                if side_tried || pos < cursor + JUMP {
                    self.cv.wait_for(&mut g, Duration::from_millis(100));
                    continue;
                }
            }
            side_tried = true;
            let b = (pos + SIDE.max(end - pos)).min(len);
            // the part already there at the start of [pos, b) is fetched again: rare
            if let Err(e) = self.side_fetch(pos, b) {
                log::debug!("media: range fetch: {e:#}; waiting for the download");
            }
        }
    }
}

#[cfg(windows)]
pub use com::ByteStream;

#[cfg(windows)]
mod com {
    use super::Inner;
    use parking_lot::{Condvar, Mutex};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
    use windows::Win32::Foundation::{E_FAIL, E_NOTIMPL};
    use windows::Win32::Media::MediaFoundation::*;
    use windows::core::{BOOL, IUnknown, Ref, implement};

    /// Closing a reader: its waiting reads end (answered with an error)
    /// and Close waits for them, so no read touches a buffer or calls
    /// Media Foundation after the reader is gone
    #[derive(Default)]
    struct Gate {
        closing: AtomicBool,
        pending: Mutex<u32>,
        done: Condvar,
    }

    thread_local! {
        /// on a read thread (a Close from inside its callback must not wait for itself)
        static ON_READ_THREAD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }

    /// A reader's view of the download: its own position
    #[implement(IMFByteStream)]
    pub struct ByteStream {
        inner: Arc<Inner>,
        pos: Arc<AtomicU64>,
        /// bytes the last asynchronous read gave
        last: Arc<AtomicU32>,
        gate: Arc<Gate>,
    }

    impl ByteStream {
        pub fn new(inner: Arc<Inner>) -> IMFByteStream {
            ByteStream {
                inner,
                pos: Arc::new(AtomicU64::new(0)),
                last: Arc::new(AtomicU32::new(0)),
                gate: Arc::new(Gate::default()),
            }
            .into()
        }
    }

    fn read(
        inner: &Inner,
        pos: &AtomicU64,
        gate: &Gate,
        pb: *mut u8,
        cb: u32,
    ) -> windows::core::Result<u32> {
        if pb.is_null() {
            return Ok(0);
        }
        let at = pos.load(Ordering::Relaxed);
        let buf = unsafe { std::slice::from_raw_parts_mut(pb, cb as usize) };
        match inner.read_at(at, buf, &gate.closing) {
            Ok(n) => {
                pos.store(at + n as u64, Ordering::Relaxed);
                Ok(n as u32)
            }
            Err(_) => Err(E_FAIL.into()),
        }
    }

    /// An asynchronous read that waits for its bytes on a thread of its
    /// own (not on Media Foundation's work queue, which the decoders share)
    struct Pending {
        pb: *mut u8,
        cb: u32,
        callback: Option<IMFAsyncCallback>,
        state: Option<IUnknown>,
    }
    // the buffer stays valid until the callback runs (the contract of
    // BeginRead), and Close waits for that; the callbacks are free-threaded
    unsafe impl Send for Pending {}

    impl IMFByteStream_Impl for ByteStream_Impl {
        fn GetCapabilities(&self) -> windows::core::Result<u32> {
            Ok(MFBYTESTREAM_IS_READABLE | MFBYTESTREAM_IS_SEEKABLE)
        }
        fn GetLength(&self) -> windows::core::Result<u64> {
            self.inner.len().map_err(|_| E_FAIL.into())
        }
        fn SetLength(&self, _: u64) -> windows::core::Result<()> {
            Err(E_NOTIMPL.into())
        }
        fn GetCurrentPosition(&self) -> windows::core::Result<u64> {
            Ok(self.pos.load(Ordering::Relaxed))
        }
        fn SetCurrentPosition(&self, p: u64) -> windows::core::Result<()> {
            self.pos.store(p, Ordering::Relaxed);
            Ok(())
        }
        fn IsEndOfStream(&self) -> windows::core::Result<BOOL> {
            let len = self
                .inner
                .len()
                .map_err(|_| windows::core::Error::from(E_FAIL))?;
            Ok((self.pos.load(Ordering::Relaxed) >= len).into())
        }
        fn Read(&self, pb: *mut u8, cb: u32, pcbread: *mut u32) -> windows::core::Result<()> {
            let n = read(&self.inner, &self.pos, &self.gate, pb, cb)?;
            if !pcbread.is_null() {
                unsafe { *pcbread = n };
            }
            Ok(())
        }
        fn BeginRead(
            &self,
            pb: *mut u8,
            cb: u32,
            callback: Ref<IMFAsyncCallback>,
            state: Ref<IUnknown>,
        ) -> windows::core::Result<()> {
            if self.gate.closing.load(Ordering::Relaxed) {
                return Err(E_FAIL.into());
            }
            let p = Pending {
                pb,
                cb,
                callback: callback.cloned(),
                state: state.cloned(),
            };
            let (inner, pos, last, gate) = (
                self.inner.clone(),
                self.pos.clone(),
                self.last.clone(),
                self.gate.clone(),
            );
            *gate.pending.lock() += 1;
            let finish = move |p: Pending| {
                let status = match read(&inner, &pos, &gate, p.pb, p.cb) {
                    Ok(n) => {
                        last.store(n, Ordering::Relaxed);
                        windows::core::HRESULT(0)
                    }
                    Err(e) => e.code(),
                };
                unsafe {
                    if let Ok(result) =
                        MFCreateAsyncResult(None, p.callback.as_ref(), p.state.as_ref())
                    {
                        let _ = result.SetStatus(status);
                        let _ = MFInvokeCallback(&result);
                    }
                }
                let mut n = gate.pending.lock();
                *n -= 1;
                gate.done.notify_all();
            };
            let at = self.pos.load(Ordering::Relaxed);
            if self.inner.ready(at, cb as u64) {
                // the bytes are in: answer at once
                finish(p);
            } else {
                std::thread::Builder::new()
                    .name("media-read".into())
                    .spawn(move || {
                        ON_READ_THREAD.with(|t| t.set(true));
                        crate::raise_priority();
                        finish(p)
                    })
                    .map_err(|_| windows::core::Error::from(E_FAIL))?;
            }
            Ok(())
        }
        fn EndRead(&self, result: Ref<IMFAsyncResult>) -> windows::core::Result<u32> {
            if let Some(r) = result.as_ref() {
                unsafe { r.GetStatus()? };
            }
            Ok(self.last.load(Ordering::Relaxed))
        }
        fn Write(&self, _: *const u8, _: u32) -> windows::core::Result<u32> {
            Err(E_NOTIMPL.into())
        }
        fn BeginWrite(
            &self,
            _: *const u8,
            _: u32,
            _: Ref<IMFAsyncCallback>,
            _: Ref<IUnknown>,
        ) -> windows::core::Result<()> {
            Err(E_NOTIMPL.into())
        }
        fn EndWrite(&self, _: Ref<IMFAsyncResult>) -> windows::core::Result<u32> {
            Err(E_NOTIMPL.into())
        }
        fn Seek(
            &self,
            origin: MFBYTESTREAM_SEEK_ORIGIN,
            offset: i64,
            _: u32,
        ) -> windows::core::Result<u64> {
            let base = if origin == msoCurrent {
                self.pos.load(Ordering::Relaxed) as i64
            } else {
                0
            };
            let p = (base + offset).max(0) as u64;
            self.pos.store(p, Ordering::Relaxed);
            Ok(p)
        }
        fn Flush(&self) -> windows::core::Result<()> {
            Ok(())
        }
        fn Close(&self) -> windows::core::Result<()> {
            self.gate.closing.store(true, Ordering::Relaxed);
            self.inner.cv.notify_all();
            if !ON_READ_THREAD.with(|t| t.get()) {
                let mut n = self.gate.pending.lock();
                while *n > 0 {
                    self.gate
                        .done
                        .wait_for(&mut n, std::time::Duration::from_millis(100));
                    self.inner.cv.notify_all();
                }
            }
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redirects_stay_on_origin() {
        let u = |s: &str| reqwest::Url::parse(s).unwrap();
        let first = u("https://cdn.zrzur.com/attachments/1/original");
        assert!(redirect_allowed(
            &first,
            &u("https://cdn.zrzur.com/attachments/1/a.mp4")
        ));
        assert!(!redirect_allowed(&first, &u("https://evil.example/a.mp4")));
        assert!(!redirect_allowed(&first, &u("http://cdn.zrzur.com/a.mp4")));
        assert!(!redirect_allowed(
            &first,
            &u("https://cdn.zrzur.com:444/a.mp4")
        ));
    }

    #[test]
    fn ranges_merge() {
        let mut v = Vec::new();
        add_range(&mut v, 10, 20);
        add_range(&mut v, 0, 5);
        add_range(&mut v, 5, 10);
        assert_eq!(v, vec![(0, 20)]);
        add_range(&mut v, 30, 40);
        assert!(covered(&v, 2, 18));
        assert!(!covered(&v, 15, 35));
    }
}

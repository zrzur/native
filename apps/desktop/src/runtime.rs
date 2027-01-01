//! The core's async runtime and the bridges to GPUI.
//!
//! Network work (REST, events socket, uploads) runs on a small tokio
//! runtime off the UI thread. GPUI's own executor awaits the results, so
//! the UI thread never blocks. GPUI's image loader goes through
//! [`ReqwestHttp`], which uses the same reqwest client stack.

use std::future::Future;

/// The shared runtime: `zrzur_core::runtime()`, the one the phone apps'
/// core (`zrzur-ffi`) uses too.
pub fn runtime() -> &'static tokio::runtime::Runtime {
    zrzur_core::runtime()
}

/// Runs a future on the core runtime; the returned future can be awaited
/// from GPUI (`cx.spawn`). Panics inside become an error, not a crash.
pub fn run<F, T>(future: F) -> impl Future<Output = anyhow::Result<T>> + Send + 'static
where
    F: Future<Output = T> + Send + 'static,
    T: Send + 'static,
{
    let handle = runtime().spawn(future);
    async move {
        handle
            .await
            .map_err(|e| anyhow::anyhow!("task failed: {e}"))
    }
}

use std::sync::Arc;

use futures::{AsyncReadExt as _, future::BoxFuture};
use gpui::http_client::{
    self, AsyncBody, HttpClient, Inner, RedirectPolicy, Request, RequestTimeout, Response, Url,
    http::HeaderValue,
};

/// Most bytes one answer to GPUI may have (pictures, icons); a larger one
/// is refused instead of filling memory
const MAX_BODY: u64 = 100 << 20;

/// A picture an activity wants to share, from its own address with its seat.
/// No redirect: it would take the seat's cookie along
pub async fn activity_picture(
    to: url::Url,
    seat: String,
    wait: std::time::Duration,
    limit: u64,
) -> Option<Vec<u8>> {
    static CLIENT: std::sync::OnceLock<Option<reqwest::Client>> = std::sync::OnceLock::new();
    let client = CLIENT
        .get_or_init(|| {
            reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .connect_timeout(wait)
                .build()
                .ok()
        })
        .as_ref()?;
    let mut cookie = reqwest::header::HeaderValue::from_str(&seat).ok()?;
    cookie.set_sensitive(true);
    let asked = client
        .get(to)
        .header("cookie", cookie)
        .header("sec-fetch-site", "same-origin")
        .header("sec-fetch-mode", "no-cors")
        .header("sec-fetch-dest", "image");
    let mut r = asked.send().await.ok()?;
    if r.status() != reqwest::StatusCode::OK || r.content_length().is_some_and(|n| n > limit) {
        return None;
    }
    let mut body = vec![];
    while let Some(part) = r.chunk().await.ok()? {
        if (body.len() + part.len()) as u64 > limit {
            return None;
        }
        body.extend_from_slice(&part);
    }
    Some(body)
}

/// A page only reads with this verb: nothing is sent along
pub fn only_reads(verb: &str) -> bool {
    verb == "GET"
}

/// GPUI's HTTP client (avatars, icons, attachments) on reqwest.
pub struct ReqwestHttp {
    follow: reqwest::Client,
    no_follow: reqwest::Client,
    rt: tokio::runtime::Handle,
    user_agent: HeaderValue,
}

impl ReqwestHttp {
    pub fn new(rt: tokio::runtime::Handle) -> Arc<dyn HttpClient> {
        let ua = zrzur_core::api::USER_AGENT.as_str();
        let build = |policy| {
            reqwest::Client::builder()
                .user_agent(ua)
                .connect_timeout(std::time::Duration::from_secs(10))
                .redirect(policy)
                .build()
                .expect("reqwest client")
        };
        Arc::new(Self {
            // (secfix) pictures from other sites may move to a CDN, but a
            // redirect never drops TLS (no http, no file:)
            follow: build(zrzur_core::net_policy::tls_redirects()),
            no_follow: build(reqwest::redirect::Policy::none()),
            rt,
            user_agent: HeaderValue::from_static(ua),
        })
    }
}

impl HttpClient for ReqwestHttp {
    fn user_agent(&self) -> Option<&HeaderValue> {
        Some(&self.user_agent)
    }

    fn proxy(&self) -> Option<&Url> {
        None
    }

    fn send(
        &self,
        req: Request<AsyncBody>,
    ) -> BoxFuture<'static, anyhow::Result<Response<AsyncBody>>> {
        let (parts, body) = req.into_parts();
        // gpui's img() loader asks for FollowAll; the default is NoFollow.
        let follow = !matches!(
            parts.extensions.get::<RedirectPolicy>(),
            None | Some(RedirectPolicy::NoFollow)
        );
        // gpui's img() also sets a RequestTimeout extension.
        let timeout = parts.extensions.get::<RequestTimeout>().map(|t| t.0);
        let client = if follow {
            self.follow.clone()
        } else {
            self.no_follow.clone()
        };
        let rt = self.rt.clone();

        Box::pin(async move {
            // Request body -> bytes (on the gpui side; AsyncReader is not Send-to-tokio friendly).
            let bytes: Vec<u8> = match body.0 {
                Inner::Empty => Vec::new(),
                Inner::Bytes(cursor) => cursor.into_inner().to_vec(),
                Inner::AsyncReader(mut reader) => {
                    let mut buf = Vec::new();
                    reader.read_to_end(&mut buf).await?;
                    buf
                }
            };

            // only web addresses: no file:, data: or other schemes
            if !matches!(parts.uri.scheme_str(), Some("https" | "http")) {
                anyhow::bail!("only http(s) addresses are fetched");
            }
            // (perf) a picture fetched before: from the disk, no network
            let cached_url = (parts.method == http_client::Method::GET && bytes.is_empty())
                .then(|| parts.uri.to_string())
                .filter(|u| disk_cache::cacheable(u));
            if let Some(url) = cached_url.clone() {
                let hit = rt
                    .spawn_blocking(move || disk_cache::read(&url))
                    .await
                    .ok()
                    .flatten();
                if let Some((kind, body)) = hit {
                    let mut builder = http_client::Response::builder().status(200);
                    if let Some(kind) = kind {
                        builder = builder.header("content-type", kind);
                    }
                    return Ok(builder.body(AsyncBody::from(body))?);
                }
            }
            let joined = rt.spawn(async move {
                let mut rb = client
                    .request(parts.method, parts.uri.to_string())
                    .headers(parts.headers)
                    .body(bytes);
                if let Some(t) = timeout {
                    rb = rb.timeout(t);
                }
                let mut resp = rb.send().await?;
                let status = resp.status();
                let headers = resp.headers().clone();
                if resp.content_length().is_some_and(|n| n > MAX_BODY) {
                    anyhow::bail!("answer too large");
                }
                let mut body = Vec::new();
                while let Some(chunk) = resp.chunk().await? {
                    if (body.len() + chunk.len()) as u64 > MAX_BODY {
                        anyhow::bail!("answer too large");
                    }
                    body.extend_from_slice(&chunk);
                }
                anyhow::Ok((status, headers, body))
            });
            let (status, headers, body) = joined.await??;
            if let Some(url) = cached_url
                && status == 200
            {
                let kind = headers
                    .get("content-type")
                    .and_then(|v| v.to_str().ok())
                    .map(str::to_owned);
                if kind.as_deref().is_none_or(|k| k.starts_with("image/")) {
                    let copy = body.clone();
                    rt.spawn_blocking(move || disk_cache::write(&url, kind.as_deref(), &copy));
                }
            }

            let mut builder = http_client::Response::builder().status(status);
            if let Some(h) = builder.headers_mut() {
                *h = headers;
            }
            Ok(builder.body(AsyncBody::from(body))?)
        })
    }
}

/// (lane infra) The first `limit` bytes of `url` through GPUI's HTTP client
/// (a text attachment's preview): screens never hold an HTTP client
/// themselves (`ui/no_http.rs`). A non-2xx answer is an error.
pub fn fetch_start(
    cx: &gpui::App,
    url: String,
    limit: u64,
) -> impl Future<Output = anyhow::Result<Vec<u8>>> + 'static {
    let client = cx.http_client();
    async move {
        let mut res = client.get(&url, AsyncBody::empty(), true).await?;
        anyhow::ensure!(res.status().is_success(), "status {}", res.status());
        let mut bytes = Vec::new();
        res.body_mut().take(limit).read_to_end(&mut bytes).await?;
        Ok(bytes)
    }
}

/// (perf, Maher 2026-12-16: "the profile and its pictures take long to
/// load") Pictures from the file server that never change under their
/// address: avatars, server icons, banners, profile backgrounds, emoji,
/// stickers, role icons and profile designs. A new picture gets a new id, so a copy on disk
/// is good forever; each launch and each profile opens them from the disk
/// instead of the network. Attachments are not kept (they can be large and
/// private). The folder is trimmed to `LIMIT`, oldest first.
mod disk_cache {
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU32, Ordering};

    // `decorations` holds avatar decorations, nameplates and profile frames.
    // Without these two every hover fetched the moving copy again (up to
    // 2 MB) and stood still for seconds first.
    const TAGS: [&str; 10] = [
        "avatars",
        "icons",
        "banners",
        "backgrounds",
        "emojis",
        "stickers",
        "role_icons",
        "server_icons",
        "decorations",
        "effects",
    ];
    const LIMIT: u64 = 256 * 1024 * 1024;
    const MAX_ONE: usize = 8 * 1024 * 1024;
    static WRITES: AtomicU32 = AtomicU32::new(0);

    /// `https://<files>/<tag>/<id>` (or `/<tag>/<id>/original`) with a kept tag
    pub fn cacheable(url: &str) -> bool {
        let Some(rest) = url.strip_prefix("https://") else {
            return false;
        };
        if rest.contains('?') || rest.contains('#') {
            return false;
        }
        let mut seg = rest.split('/').skip(1);
        let (Some(tag), Some(id)) = (seg.next(), seg.next()) else {
            return false;
        };
        TAGS.contains(&tag)
            && !id.is_empty()
            && id.len() <= 64
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    }

    fn dir() -> PathBuf {
        crate::session::data_dir().join("cache").join("pictures")
    }

    /// FNV-1a, 128 bits from two seeds: the same name on every run
    fn name(url: &str) -> String {
        let hash = |seed: u64| {
            url.bytes()
                .fold(seed, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3))
        };
        format!(
            "{:016x}{:016x}",
            hash(0xcbf29ce484222325),
            hash(0x84222325cbf29ce4)
        )
    }

    /// The kept copy: its content type (first line) and bytes
    pub fn read(url: &str) -> Option<(Option<String>, Vec<u8>)> {
        let data = std::fs::read(dir().join(name(url))).ok()?;
        let nl = data.iter().position(|b| *b == b'\n')?;
        let kind = std::str::from_utf8(&data[..nl]).ok()?.to_owned();
        let body = data[nl + 1..].to_vec();
        (!body.is_empty()).then_some(((!kind.is_empty()).then_some(kind), body))
    }

    pub fn write(url: &str, kind: Option<&str>, body: &[u8]) {
        if body.is_empty() || body.len() > MAX_ONE {
            return;
        }
        let dir = dir();
        if std::fs::create_dir_all(&dir).is_err() {
            return;
        }
        let mut data = Vec::with_capacity(body.len() + 32);
        data.extend_from_slice(kind.unwrap_or("").replace('\n', "").as_bytes());
        data.push(b'\n');
        data.extend_from_slice(body);
        // written whole under another name, then renamed: never half a file
        let path = dir.join(name(url));
        let tmp = path.with_extension("part");
        if std::fs::write(&tmp, &data).is_ok() && std::fs::rename(&tmp, &path).is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
        if WRITES.fetch_add(1, Ordering::Relaxed) % 100 == 0 {
            trim(&dir);
        }
    }

    /// Oldest first until the folder is under `LIMIT` again
    fn trim(dir: &std::path::Path) {
        let Ok(list) = std::fs::read_dir(dir) else {
            return;
        };
        let mut files: Vec<(std::time::SystemTime, u64, PathBuf)> = list
            .flatten()
            .filter_map(|e| {
                let m = e.metadata().ok()?;
                Some((m.modified().ok()?, m.len(), e.path()))
            })
            .collect();
        let mut total: u64 = files.iter().map(|f| f.1).sum();
        if total <= LIMIT {
            return;
        }
        files.sort_by_key(|f| f.0);
        for (_, len, path) in files {
            if total <= LIMIT * 3 / 4 {
                break;
            }
            if std::fs::remove_file(&path).is_ok() {
                total -= len;
            }
        }
    }

    #[cfg(test)]
    mod tests {
        #[test]
        fn only_file_server_pictures() {
            assert!(super::cacheable(
                "https://cdn.zrzur.com/avatars/01HZY8ABCDEF"
            ));
            assert!(super::cacheable(
                "https://cdn.zrzur.com/emojis/01HZY8ABCDEF/original"
            ));
            assert!(super::cacheable(
                "https://cdn.zrzur.com/decorations/01HZY8ABCDEF/original"
            ));
            assert!(super::cacheable(
                "https://cdn.zrzur.com/effects/01HZY8ABCDEF/original"
            ));
            assert!(!super::cacheable(
                "https://cdn.zrzur.com/attachments/01HZY8ABCDEF"
            ));
            assert!(!super::cacheable(
                "http://cdn.zrzur.com/avatars/01HZY8ABCDEF"
            ));
            assert!(!super::cacheable(
                "https://cdn.zrzur.com/avatars/01HZY8?x=1"
            ));
            assert!(!super::cacheable("https://cdn.zrzur.com/avatars/../../etc"));
            assert_eq!(super::name("a"), super::name("a"));
            assert_ne!(super::name("a"), super::name("b"));
        }
    }
}

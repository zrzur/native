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
    async move { handle.await.map_err(|e| anyhow::anyhow!("task failed: {e}")) }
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

/// GPUI's HTTP client (avatars, icons, attachments) on reqwest.
pub struct ReqwestHttp {
    follow: reqwest::Client,
    no_follow: reqwest::Client,
    rt: tokio::runtime::Handle,
    user_agent: HeaderValue,
}

impl ReqwestHttp {
    pub fn new(rt: tokio::runtime::Handle) -> Arc<dyn HttpClient> {
        let ua = zrzur_core::api::USER_AGENT;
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
        let client = if follow { self.follow.clone() } else { self.no_follow.clone() };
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
pub fn fetch_start(cx: &gpui::App, url: String, limit: u64) -> impl Future<Output = anyhow::Result<Vec<u8>>> + 'static {
    let client = cx.http_client();
    async move {
        let mut res = client.get(&url, AsyncBody::empty(), true).await?;
        anyhow::ensure!(res.status().is_success(), "status {}", res.status());
        let mut bytes = Vec::new();
        res.body_mut().take(limit).read_to_end(&mut bytes).await?;
        Ok(bytes)
    }
}

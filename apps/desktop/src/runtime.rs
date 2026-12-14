//! The core's async runtime and the bridges to GPUI.
//!
//! Network work (REST, events socket, uploads) runs on a small tokio
//! runtime off the UI thread. GPUI's own executor awaits the results, so
//! the UI thread never blocks. GPUI's image loader goes through
//! [`ReqwestHttp`], which uses the same reqwest client stack.

use std::future::Future;
use std::sync::OnceLock;


static RUNTIME: OnceLock<tokio::runtime::Runtime> = OnceLock::new();

/// The shared runtime (two worker threads: networking is I/O bound).
pub fn runtime() -> &'static tokio::runtime::Runtime {
    RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("zrzur-core")
            .enable_all()
            .build()
            .expect("tokio runtime")
    })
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
                .redirect(policy)
                .build()
                .expect("reqwest client")
        };
        Arc::new(Self {
            follow: build(reqwest::redirect::Policy::limited(10)),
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

            let joined = rt.spawn(async move {
                let mut rb = client
                    .request(parts.method, parts.uri.to_string())
                    .headers(parts.headers)
                    .body(bytes);
                if let Some(t) = timeout {
                    rb = rb.timeout(t);
                }
                let resp = rb.send().await?;
                let status = resp.status();
                let headers = resp.headers().clone();
                let body = resp.bytes().await?;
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

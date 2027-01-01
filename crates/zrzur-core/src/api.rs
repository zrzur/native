//! The REST client: one generic request path (auth headers, MFA ticket,
//! idempotency, rate limits, typed errors) and typed route methods in
//! [`crate::routes`], grouped like the backend's route modules.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use reqwest::{Method, StatusCode};
use serde::Serialize;
use serde::de::DeserializeOwned;

use zrzur_types::ApiError as ServerError;

/// Everything a request can fail with.
#[derive(Debug, Clone)]
pub enum ApiError {
    /// The server answered with one of its error types (`InvalidCredentials`, …).
    Server {
        status: u16,
        error: Box<ServerError>,
    },
    /// The server answered with an error body we could not read.
    Status { status: u16, body: String },
    /// No answer: offline, DNS, TLS, timeout.
    Network(String),
    /// The answer did not match the expected type.
    Decode(String),
}

impl ApiError {
    /// The server's error type name (`"InvalidCredentials"`), for messages and tests.
    pub fn kind(&self) -> Option<String> {
        match self {
            ApiError::Server { error, .. } => {
                let v = serde_json::to_value(&error.error_type).ok()?;
                v.get("type").and_then(|t| t.as_str()).map(str::to_owned)
            }
            // (lane features) an error type this build does not know yet
            // still has its name in the body (`{"type":"…"}`)
            ApiError::Status { body, .. } => serde_json::from_str::<serde_json::Value>(body)
                .ok()?
                .get("type")?
                .as_str()
                .map(str::to_owned),
            _ => None,
        }
    }

    pub fn status(&self) -> Option<u16> {
        match self {
            ApiError::Server { status, .. } | ApiError::Status { status, .. } => Some(*status),
            _ => None,
        }
    }

    pub fn is_network(&self) -> bool {
        matches!(self, ApiError::Network(_))
    }

    /// A number the server's error carries (`max` of `TooManyStickers`, …),
    /// also for error types this build does not know yet.
    pub fn number(&self, field: &str) -> Option<u64> {
        let v = match self {
            ApiError::Server { error, .. } => serde_json::to_value(&error.error_type).ok()?,
            ApiError::Status { body, .. } => {
                serde_json::from_str::<serde_json::Value>(body).ok()?
            }
            _ => return None,
        };
        v.get(field)?.as_u64()
    }
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ApiError::Server { status, .. } => {
                write!(
                    f,
                    "{} ({status})",
                    self.kind().unwrap_or_else(|| "error".into())
                )
            }
            ApiError::Status { status, body } => write!(f, "HTTP {status}: {body}"),
            ApiError::Network(e) => write!(f, "network: {e}"),
            ApiError::Decode(e) => write!(f, "unexpected answer: {e}"),
        }
    }
}

impl std::error::Error for ApiError {}

pub type Result<T> = std::result::Result<T, ApiError>;

/// The app's one tokio runtime ([`set_runtime`]). A request awaited outside
/// any tokio runtime (a GPUI task, say) moves onto it instead of panicking
/// with "there is no reactor running" (reqwest's sockets and the rate-limit
/// timers need tokio's reactor).
static RUNTIME: std::sync::OnceLock<tokio::runtime::Handle> = std::sync::OnceLock::new();

/// Registers the runtime requests fall back to (once, at start).
pub fn set_runtime(handle: tokio::runtime::Handle) {
    let _ = RUNTIME.set(handle);
}

/// The runtime to move onto: set, and this thread is not inside a runtime.
fn fallback_runtime() -> Option<&'static tokio::runtime::Handle> {
    if tokio::runtime::Handle::try_current().is_ok() {
        return None;
    }
    let rt = RUNTIME.get()?;
    log::warn!(
        "api: a request was awaited outside the tokio runtime; moved onto it (wrap it in runtime::run)"
    );
    Some(rt)
}

fn task_failed(e: tokio::task::JoinError) -> ApiError {
    ApiError::Network(format!("task failed: {e}"))
}

/// Extra headers some routes need.
#[derive(Clone, Debug, Default)]
pub struct Extra {
    /// `X-MFA-Ticket` for sensitive account actions.
    pub mfa_ticket: Option<String>,
    /// `Idempotency-Key`: a retried send is not sent twice.
    pub idempotency_key: Option<String>,
    /// `X-Audit-Log-Reason` on moderation actions.
    pub audit_reason: Option<String>,
}

/// Rate-limit state, per bucket, from the `X-RateLimit-*` headers.
#[derive(Default)]
struct Limits {
    /// path group → bucket name
    groups: HashMap<String, String>,
    /// bucket → when it opens again (when the last answer said 0 remaining)
    closed_until: HashMap<String, Instant>,
}

/// The group a path belongs to until the server tells us its bucket:
/// method plus the first three segments (ids make separate buckets).
fn path_group(method: &Method, path: &str) -> String {
    let path = path.split('?').next().unwrap_or(path);
    let segs: Vec<&str> = path.trim_start_matches('/').split('/').take(3).collect();
    format!("{method} {}", segs.join("/"))
}

#[derive(Clone)]
pub struct Api {
    http: reqwest::Client,
    base: Arc<str>,
    token: Option<Arc<str>>,
    /// The token is a bot's: sent as `X-Bot-Token` instead of
    /// `X-Session-Token` ([`Api::with_bot_token`]).
    bot: bool,
    limits: Arc<Mutex<Limits>>,
}

impl std::fmt::Debug for Api {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Api")
            .field("base", &self.base)
            .field("signed_in", &self.token.is_some())
            .field("bot", &self.bot)
            .finish()
    }
}

/// The product version (`26.6.0-beta.1`) when the build sets `ZRZUR_VERSION`
/// (the desktop release, packaging/build-windows.ps1; the app shows the same
/// one, apps/desktop/build.rs), else this crate's version
pub const PRODUCT_VERSION: &str = match option_env!("ZRZUR_VERSION") {
    Some(v) if !v.is_empty() => v,
    _ => env!("CARGO_PKG_VERSION"),
};

/// The `User-Agent` the app sends, with the product version
pub static USER_AGENT: std::sync::LazyLock<String> =
    std::sync::LazyLock::new(|| format!("ZrzurDesktop/{PRODUCT_VERSION} (native)"));

impl Api {
    pub fn new(base: &str) -> Self {
        Self::with_user_agent(base, USER_AGENT.as_str())
    }

    /// [`Self::new`] with another `User-Agent` (a bot's or a tool's name and
    /// version, so the server's logs tell clients apart).
    pub fn with_user_agent(base: &str, user_agent: &str) -> Self {
        let http = reqwest::Client::builder()
            .user_agent(user_agent)
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(60))
            // our token headers must never follow a redirect to another site
            .redirect(crate::net_policy::same_origin_redirects())
            .build()
            .expect("http client");
        Self {
            http,
            base: base.trim_end_matches('/').into(),
            token: None,
            bot: false,
            limits: Default::default(),
        }
    }

    /// The same client (connection pool, limits) with a session token.
    pub fn with_token(&self, token: Option<&str>) -> Self {
        Self {
            token: token.map(Into::into),
            bot: false,
            ..self.clone()
        }
    }

    /// The same client with a bot's token (sent as `X-Bot-Token`, as the
    /// server expects from bots). The events socket takes either kind.
    pub fn with_bot_token(&self, token: &str) -> Self {
        Self {
            token: Some(token.into()),
            bot: true,
            ..self.clone()
        }
    }

    /// True when the token is a bot's ([`Self::with_bot_token`]).
    pub fn is_bot(&self) -> bool {
        self.bot
    }

    /// The token's header name: `X-Bot-Token` for a bot, else `X-Session-Token`.
    fn token_header(&self) -> &'static str {
        if self.bot {
            "X-Bot-Token"
        } else {
            "X-Session-Token"
        }
    }

    pub fn base(&self) -> &str {
        &self.base
    }

    pub fn token(&self) -> Option<&str> {
        self.token.as_deref()
    }

    pub fn http(&self) -> &reqwest::Client {
        &self.http
    }

    /// Absolute URL for an API path.
    pub fn url(&self, path: &str) -> String {
        format!("{}{path}", self.base)
    }

    async fn wait_for_bucket(&self, group: &str) {
        let until = {
            let l = self.limits.lock();
            l.groups
                .get(group)
                .and_then(|b| l.closed_until.get(b).copied())
        };
        if let Some(until) = until {
            let now = Instant::now();
            if until > now {
                tokio::time::sleep(until - now).await;
            }
        }
    }

    fn note_limits(&self, group: &str, headers: &reqwest::header::HeaderMap) {
        let h = |name: &str| {
            headers
                .get(name)
                .and_then(|v| v.to_str().ok())
                .map(str::to_owned)
        };
        let Some(bucket) = h("x-ratelimit-bucket") else {
            return;
        };
        let remaining = h("x-ratelimit-remaining").and_then(|v| v.parse::<u64>().ok());
        let reset_ms = h("x-ratelimit-reset-after").and_then(|v| v.parse::<u64>().ok());
        let mut l = self.limits.lock();
        l.groups.insert(group.to_owned(), bucket.clone());
        match (remaining, reset_ms) {
            (Some(0), Some(ms)) => {
                l.closed_until
                    .insert(bucket, Instant::now() + Duration::from_millis(ms));
            }
            _ => {
                l.closed_until.remove(&bucket);
            }
        }
    }

    /// Sends a request and returns the raw body. Waits out rate limits and
    /// retries a 429 up to three times.
    pub async fn send_raw(
        &self,
        method: Method,
        path: &str,
        body: Option<serde_json::Value>,
        extra: &Extra,
    ) -> Result<Vec<u8>> {
        if let Some(rt) = fallback_runtime() {
            let (me, path, extra) = (self.clone(), path.to_owned(), extra.clone());
            return rt
                .spawn(async move { me.send_raw_here(method, &path, body, &extra).await })
                .await
                .map_err(task_failed)?;
        }
        self.send_raw_here(method, path, body, extra).await
    }

    async fn send_raw_here(
        &self,
        method: Method,
        path: &str,
        body: Option<serde_json::Value>,
        extra: &Extra,
    ) -> Result<Vec<u8>> {
        if read_only() && changes(&method, path) {
            log::warn!("test run, reads only: {method} not sent");
            return Err(ApiError::Network("test run: reads only".into()));
        }
        let group = path_group(&method, path);
        let mut attempts = 0;
        loop {
            self.wait_for_bucket(&group).await;
            let mut req = self.http.request(method.clone(), self.url(path));
            if let Some(token) = &self.token {
                req = req.header(self.token_header(), &**token);
            }
            if let Some(t) = &extra.mfa_ticket {
                req = req.header("X-MFA-Ticket", t);
            }
            if let Some(k) = &extra.idempotency_key {
                req = req.header("Idempotency-Key", k);
            }
            if let Some(r) = &extra.audit_reason {
                req = req.header("X-Audit-Log-Reason", r);
            }
            if let Some(b) = &body {
                req = req.json(b);
            }
            let res = req
                .send()
                .await
                .map_err(|e| ApiError::Network(e.to_string()))?;
            let status = res.status();
            self.note_limits(&group, res.headers());
            let bytes = res
                .bytes()
                .await
                .map_err(|e| ApiError::Network(e.to_string()))?;
            if status == StatusCode::TOO_MANY_REQUESTS && attempts < 3 {
                attempts += 1;
                let wait = serde_json::from_slice::<serde_json::Value>(&bytes)
                    .ok()
                    .and_then(|v| v.get("retry_after").and_then(|r| r.as_u64()))
                    .unwrap_or(1000);
                tokio::time::sleep(Duration::from_millis(wait.min(60_000))).await;
                continue;
            }
            if !status.is_success() {
                // (lane people) which request failed, ids left out: a
                // lasting "not found" line is then traceable from the log
                if cfg!(debug_assertions)
                    && status.is_client_error()
                    && status != StatusCode::UNAUTHORIZED
                {
                    let shape: Vec<&str> = path
                        .split('?')
                        .next()
                        .unwrap_or_default()
                        .split('/')
                        .map(|seg| {
                            if seg.len() >= 20
                                && seg
                                    .bytes()
                                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
                            {
                                ":id"
                            } else {
                                seg
                            }
                        })
                        .collect();
                    log::warn!("api: {method} {} -> {}", shape.join("/"), status.as_u16());
                }
                return Err(error_of(status, &bytes));
            }
            return Ok(bytes.to_vec());
        }
    }

    pub async fn request<T: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        body: Option<serde_json::Value>,
        extra: &Extra,
    ) -> Result<T> {
        let bytes = self.send_raw(method, path, body, extra).await?;
        // a bot's live progress bar, not in the pinned models yet
        zrzur_types::embed_progress::note_bytes(&bytes);
        // role name styles (proposal 0052), not in the pinned models yet
        zrzur_types::role_name_style::note_bytes(&bytes);
        // activities of bots (proposal 0067): the server's switch
        zrzur_types::room_app::note_bytes(&bytes);
        zrzur_types::room_activity::note_bytes(&bytes);
        // private threads and the quiet time of threads
        zrzur_types::thread_extra::note_bytes(&bytes);
        let slice: &[u8] = if bytes.is_empty() { b"null" } else { &bytes };
        serde_json::from_slice(slice)
            .map_err(|e| ApiError::Decode(format!("{path}: {e}; body: {}", body_preview(slice))))
    }

    pub async fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T> {
        self.request(Method::GET, path, None, &Extra::default())
            .await
    }

    pub async fn post<T: DeserializeOwned>(&self, path: &str, body: &impl Serialize) -> Result<T> {
        self.request(Method::POST, path, Some(to_json(body)?), &Extra::default())
            .await
    }

    pub async fn put<T: DeserializeOwned>(&self, path: &str, body: &impl Serialize) -> Result<T> {
        self.request(Method::PUT, path, Some(to_json(body)?), &Extra::default())
            .await
    }

    pub async fn patch<T: DeserializeOwned>(&self, path: &str, body: &impl Serialize) -> Result<T> {
        self.request(Method::PATCH, path, Some(to_json(body)?), &Extra::default())
            .await
    }

    pub async fn delete(&self, path: &str) -> Result<()> {
        self.send_raw(Method::DELETE, path, None, &Extra::default())
            .await
            .map(|_| ())
    }

    /// Uploads one file to the file server (autumn) and returns its id.
    ///
    /// `files_base` is the instance's `features.autumn.url`
    /// ([`crate::routes::InstanceConfig::files_url`]); `tag` is the bucket:
    /// `avatars`, `backgrounds`, `icons`, `banners`, `attachments`, `emojis`.
    /// Sent like the web: `POST {files}/{tag}`, multipart field `file`,
    /// `X-Session-Token`. A 429 is waited out and retried up to three times.
    pub async fn upload(
        &self,
        files_base: &str,
        tag: &str,
        filename: &str,
        bytes: &[u8],
        content_type: &str,
    ) -> Result<String> {
        if let Some(rt) = fallback_runtime() {
            let (me, base, tag, name, bytes, ct) = (
                self.clone(),
                files_base.to_owned(),
                tag.to_owned(),
                filename.to_owned(),
                bytes.to_vec(),
                content_type.to_owned(),
            );
            return rt
                .spawn(async move { me.upload_here(&base, &tag, &name, &bytes, &ct).await })
                .await
                .map_err(task_failed)?;
        }
        self.upload_here(files_base, tag, filename, bytes, content_type)
            .await
    }

    async fn upload_here(
        &self,
        files_base: &str,
        tag: &str,
        filename: &str,
        bytes: &[u8],
        content_type: &str,
    ) -> Result<String> {
        // (secfix) never send the token to a file server without TLS
        if !crate::net_policy::api_url_allowed(files_base) {
            return Err(ApiError::Network("insecure file server address".into()));
        }
        let url = format!("{}/{}", files_base.trim_end_matches('/'), seg(tag));
        let boundary = multipart_boundary();
        let body = multipart_body(&boundary, filename, content_type, bytes);
        let mut attempts = 0;
        loop {
            let mut req = self
                .http
                .post(&url)
                .header(
                    "Content-Type",
                    format!("multipart/form-data; boundary={boundary}"),
                )
                .body(body.clone());
            if let Some(token) = &self.token {
                req = req.header(self.token_header(), &**token);
            }
            let res = req
                .send()
                .await
                .map_err(|e| ApiError::Network(e.to_string()))?;
            let status = res.status();
            let bytes = res
                .bytes()
                .await
                .map_err(|e| ApiError::Network(e.to_string()))?;
            if status == StatusCode::TOO_MANY_REQUESTS && attempts < 3 {
                attempts += 1;
                let wait = serde_json::from_slice::<serde_json::Value>(&bytes)
                    .ok()
                    .and_then(|v| v.get("retry_after").and_then(|r| r.as_u64()))
                    .unwrap_or(1000);
                tokio::time::sleep(Duration::from_millis(wait.min(60_000))).await;
                continue;
            }
            if !status.is_success() {
                return Err(error_of(status, &bytes));
            }
            let v: serde_json::Value = serde_json::from_slice(&bytes).map_err(|e| {
                ApiError::Decode(format!("upload: {e}; body: {}", body_preview(&bytes)))
            })?;
            return v
                .get("id")
                .and_then(|i| i.as_str())
                .map(str::to_owned)
                .ok_or_else(|| ApiError::Decode(format!("upload: no id in {v}")));
        }
    }

    /// For routes that answer 204 with no body.
    pub async fn send_empty(
        &self,
        method: Method,
        path: &str,
        body: Option<serde_json::Value>,
    ) -> Result<()> {
        self.send_raw(method, path, body, &Extra::default())
            .await
            .map(|_| ())
    }
}

pub(crate) fn to_json(body: &impl Serialize) -> Result<serde_json::Value> {
    serde_json::to_value(body).map_err(|e| ApiError::Decode(e.to_string()))
}

/// What of an unreadable answer goes into an error (and so into logs): its
/// first 300 characters in a debug build, only its size in a release build
/// (it can hold another person's data).
fn body_preview(body: &[u8]) -> String {
    if cfg!(debug_assertions) {
        String::from_utf8_lossy(body).chars().take(300).collect()
    } else {
        format!("<{} bytes>", body.len())
    }
}

/// (lane e2ee) An error as if the server had answered `status` with `body`.
pub fn error_from_body(status: u16, body: &[u8]) -> ApiError {
    error_of(
        StatusCode::from_u16(status).unwrap_or(StatusCode::BAD_REQUEST),
        body,
    )
}

fn error_of(status: StatusCode, body: &[u8]) -> ApiError {
    match serde_json::from_slice::<ServerError>(body) {
        Ok(error) => ApiError::Server {
            status: status.as_u16(),
            error: Box::new(error),
        },
        Err(_) => ApiError::Status {
            status: status.as_u16(),
            body: String::from_utf8_lossy(body).chars().take(300).collect(),
        },
    }
}

/// A boundary that cannot occur by chance in the file.
fn multipart_boundary() -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("----ZrzurNativeBoundary{nanos:032x}")
}

/// A `multipart/form-data` body with one file part named `file`, as a
/// browser's `FormData.append("file", blob, name)` sends it. Quotes and line
/// breaks in the file name are escaped the way browsers do (`%22`, `%0D`, `%0A`).
pub fn multipart_body(boundary: &str, filename: &str, content_type: &str, bytes: &[u8]) -> Vec<u8> {
    let name = filename
        .replace('"', "%22")
        .replace('\r', "%0D")
        .replace('\n', "%0A");
    let content_type = if content_type.is_empty() || content_type.contains(['\r', '\n']) {
        "application/octet-stream"
    } else {
        content_type
    };
    let mut out = Vec::with_capacity(bytes.len() + 256);
    out.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    out.extend_from_slice(
        format!("Content-Disposition: form-data; name=\"file\"; filename=\"{name}\"\r\n")
            .as_bytes(),
    );
    out.extend_from_slice(format!("Content-Type: {content_type}\r\n\r\n").as_bytes());
    out.extend_from_slice(bytes);
    out.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    out
}

/// Percent-encodes one path segment (emoji in reaction routes, usernames).
pub fn seg(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// `?a=1&b=x` from a serialisable options struct (None fields left out).
pub fn query(opts: &impl Serialize) -> String {
    match serde_urlencoded::to_string(opts) {
        Ok(q) if !q.is_empty() => format!("?{q}"),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segments_are_encoded() {
        assert_eq!(seg("😀"), "%F0%9F%98%80");
        assert_eq!(seg("01ABC"), "01ABC");
    }

    #[test]
    fn multipart_body_has_one_file_part() {
        let body = multipart_body("B", "a\"b\r\n.png", "image/png", &[0, 1, 2]);
        let mut want = b"--B\r\nContent-Disposition: form-data; name=\"file\"; filename=\"a%22b%0D%0A.png\"\r\nContent-Type: image/png\r\n\r\n".to_vec();
        want.extend_from_slice(&[0, 1, 2]);
        want.extend_from_slice(b"\r\n--B--\r\n");
        assert_eq!(body, want);
        let body = multipart_body("B", "x", "", b"");
        assert!(
            String::from_utf8_lossy(&body).contains("Content-Type: application/octet-stream\r\n")
        );
        assert!(multipart_boundary().len() > 30);
    }

    #[test]
    fn groups_follow_ids() {
        assert_eq!(
            path_group(&Method::POST, "/channels/01A/messages?x=1"),
            "POST channels/01A/messages"
        );
        assert_eq!(path_group(&Method::GET, "/users/@me"), "GET users/@me");
    }

    #[test]
    fn server_errors_are_typed() {
        let e = error_of(
            StatusCode::UNAUTHORIZED,
            br#"{"type":"InvalidCredentials","location":"x"}"#,
        );
        assert_eq!(e.kind().as_deref(), Some("InvalidCredentials"));
        assert_eq!(e.status(), Some(401));
        let e = error_of(StatusCode::BAD_GATEWAY, b"<html>");
        assert!(matches!(e, ApiError::Status { status: 502, .. }));
    }

    #[test]
    fn query_skips_empty() {
        #[derive(Serialize)]
        struct O {
            #[serde(skip_serializing_if = "Option::is_none")]
            limit: Option<u32>,
            #[serde(skip_serializing_if = "Option::is_none")]
            before: Option<String>,
        }
        assert_eq!(
            query(&O {
                limit: Some(50),
                before: None
            }),
            "?limit=50"
        );
        assert_eq!(
            query(&O {
                limit: None,
                before: None
            }),
            ""
        );
    }
}

/// `ZRZUR_TEST_READ_ONLY=1`: a picture run on a real login sends nothing that
/// changes the account or a server, whatever its scripted clicks land on.
fn read_only() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("ZRZUR_TEST_READ_ONLY").is_ok_and(|v| v == "1"))
}

/// Everything but a plain read; searches are reads sent as POST.
fn changes(method: &Method, path: &str) -> bool {
    let route = path.split('?').next().unwrap_or_default();
    *method != Method::GET && !(*method == Method::POST && route.ends_with("/search"))
}

#[cfg(test)]
mod read_only_tests {
    use super::*;

    #[test]
    fn only_reads_pass() {
        assert!(!changes(&Method::GET, "/users/@me"));
        assert!(!changes(&Method::POST, "/channels/A/search"));
        assert!(changes(&Method::POST, "/channels/A/messages?x=/search"));
        assert!(changes(&Method::PATCH, "/users/@me"));
        assert!(changes(&Method::PUT, "/channels/A/ack/B"));
        assert!(changes(&Method::DELETE, "/servers/A"));
    }
}

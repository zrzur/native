//! (secfix) Sessions signed out on this device that the server has not yet
//! confirmed as ended.
//!
//! The local token is gone the moment the person signs out, but the server
//! keeps a session valid until it is told otherwise (sessions do not expire).
//! So every sign-out is first written down here and only crossed off once
//! the server answered for good: done, or the token is already invalid.
//! While the server cannot be reached, is overloaded (5xx) or rate-limits
//! (429), the logout is tried again with growing waits, again at the next
//! start of the app and whenever the events socket comes back.
//!
//! What is kept: the list (server address, session id, when) in a small
//! JSON file in the data folder, and each token in the OS credential store
//! (`revoke/<session id>`), never in a plain file.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::api::{Api, ApiError};
use crate::platform::{Paths, SecureStore};
use crate::runtime;

/// Most sign-outs kept waiting (the oldest go first past this).
pub const MAX_PENDING: usize = 50;
/// A sign-out the server never confirmed is given up after this long.
pub const MAX_AGE: Duration = Duration::from_secs(90 * 24 * 3600);

/// One sign-out waiting for the server (no secret here: the token is in
/// the credential store under [`token_entry`]).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Pending {
    pub api: String,
    pub session_id: String,
    /// Seconds since 1970 when it was signed out here.
    pub since: u64,
}

/// What one logout attempt tells about a pending sign-out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// The session is ended (or the token was already invalid): cross it off.
    Done,
    /// Try again later (offline, 5xx, 429).
    Retry,
}

/// How a logout answer is read: success and 401 (token no longer valid)
/// end it; no answer, 429 and 5xx are tried again; any other refusal would
/// not change on retry, so it ends too (logged).
pub fn verdict(result: &Result<(), ApiError>) -> Verdict {
    match result {
        Ok(()) => Verdict::Done,
        Err(ApiError::Network(_)) => Verdict::Retry,
        Err(e) => match e.status() {
            Some(401) => Verdict::Done,
            Some(429) => Verdict::Retry,
            Some(s) if s >= 500 => Verdict::Retry,
            _ => {
                log::warn!("logout: the server refused ({:?}); not retried", e.status());
                Verdict::Done
            }
        },
    }
}

/// The credential store entry holding the token of a pending sign-out.
pub fn token_entry(session_id: &str) -> String {
    format!("revoke/{session_id}")
}

fn list_file(paths: &dyn Paths) -> PathBuf {
    paths.data_dir().join("pending-signouts.json")
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Read-modify-write of the list happens under this lock.
static LIST: parking_lot::Mutex<()> = parking_lot::Mutex::new(());

fn load(paths: &dyn Paths) -> Vec<Pending> {
    std::fs::read(list_file(paths))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

fn save(paths: &dyn Paths, list: &[Pending]) {
    let file = list_file(paths);
    if list.is_empty() {
        let _ = std::fs::remove_file(&file);
        return;
    }
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(json) = serde_json::to_vec_pretty(list) {
        let tmp = file.with_extension("json.tmp");
        if std::fs::write(&tmp, json).is_ok() {
            let _ = std::fs::rename(tmp, file);
        }
    }
}

/// The sign-outs still waiting (for tests and diagnostics).
pub fn pending(paths: &dyn Paths) -> Vec<Pending> {
    let _g = LIST.lock();
    load(paths)
}

/// Writes a sign-out down before anything else happens to the token.
/// False when the token could not be kept (then only this run retries).
pub fn add(
    paths: &dyn Paths,
    secure: &dyn SecureStore,
    api: &str,
    session_id: &str,
    token: &str,
) -> bool {
    if session_id.is_empty() {
        return false;
    }
    if secure.set(&token_entry(session_id), token).is_err() {
        log::warn!("logout: the credential store refused the pending sign-out");
        return false;
    }
    let _g = LIST.lock();
    let mut list = load(paths);
    list.retain(|p| p.session_id != session_id);
    list.push(Pending {
        api: api.to_owned(),
        session_id: session_id.to_owned(),
        since: now(),
    });
    while list.len() > MAX_PENDING {
        let old = list.remove(0);
        let _ = secure.delete(&token_entry(&old.session_id));
    }
    save(paths, &list);
    true
}

/// Crosses a sign-out off (list and token).
pub fn remove(paths: &dyn Paths, secure: &dyn SecureStore, session_id: &str) {
    let _ = secure.delete(&token_entry(session_id));
    let _g = LIST.lock();
    let mut list = load(paths);
    let before = list.len();
    list.retain(|p| p.session_id != session_id);
    if list.len() != before {
        save(paths, &list);
    }
}

/// Ends a session on the server in the background: written down first
/// ([`add`]), then tried now and again after 5 s, 30 s, 2 min, 10 min and
/// 30 min while the answer says "later" ([`verdict`]). Crossed off on a
/// final answer; otherwise it stays for [`retry_all`].
pub fn end_on_server(
    paths: Arc<dyn Paths>,
    secure: Arc<dyn SecureStore>,
    api: Api,
    session_id: &str,
) {
    let Some(token) = api.token().map(str::to_owned) else {
        return;
    };
    let kept = add(
        paths.as_ref(),
        secure.as_ref(),
        api.base(),
        session_id,
        &token,
    );
    let session_id = session_id.to_owned();
    let _guard = runtime::runtime().enter();
    runtime::spawn(async move {
        let waits = [5u64, 30, 120, 600, 1800];
        for (attempt, wait) in std::iter::once(0).chain(waits).enumerate() {
            if wait > 0 {
                tokio::time::sleep(Duration::from_secs(wait)).await;
            }
            // another run (start, reconnect) may have finished it meanwhile
            if kept && !load_has(paths.as_ref(), &session_id) {
                return;
            }
            if verdict(&api.logout().await) == Verdict::Done {
                if kept {
                    remove(paths.as_ref(), secure.as_ref(), &session_id);
                }
                return;
            }
            log::debug!("logout: not ended yet (try {})", attempt + 1);
        }
        log::info!("logout: the server did not confirm; tried again at the next start");
    });
}

fn load_has(paths: &dyn Paths, session_id: &str) -> bool {
    let _g = LIST.lock();
    load(paths).iter().any(|p| p.session_id == session_id)
}

static RETRYING: AtomicBool = AtomicBool::new(false);

/// Tries every waiting sign-out once (at start, when the socket is back).
/// One run at a time; entries older than [`MAX_AGE`] or whose token is gone
/// are dropped.
pub fn retry_all(paths: Arc<dyn Paths>, secure: Arc<dyn SecureStore>) {
    let list = pending(paths.as_ref());
    if list.is_empty() || RETRYING.swap(true, Ordering::SeqCst) {
        return;
    }
    let _guard = runtime::runtime().enter();
    runtime::spawn(async move {
        retry_list(paths.as_ref(), secure.as_ref(), list).await;
        RETRYING.store(false, Ordering::SeqCst);
    });
}

async fn retry_list(paths: &dyn Paths, secure: &dyn SecureStore, list: Vec<Pending>) {
    let now = now();
    for p in list {
        let token = secure.get(&token_entry(&p.session_id));
        let too_old = now.saturating_sub(p.since) > MAX_AGE.as_secs();
        let Some(token) = token.filter(|_| !too_old) else {
            remove(paths, secure, &p.session_id);
            continue;
        };
        if !crate::net_policy::api_url_allowed(&p.api) {
            remove(paths, secure, &p.session_id);
            continue;
        }
        let api = Api::new(&p.api).with_token(Some(&token));
        if verdict(&api.logout().await) == Verdict::Done {
            remove(paths, secure, &p.session_id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::{FixedPaths, MemorySecureStore};

    fn server(status: u16) -> ApiError {
        ApiError::Status {
            status,
            body: String::new(),
        }
    }

    #[test]
    fn verdicts() {
        assert_eq!(verdict(&Ok(())), Verdict::Done);
        assert_eq!(verdict(&Err(server(401))), Verdict::Done);
        assert_eq!(verdict(&Err(server(429))), Verdict::Retry);
        assert_eq!(verdict(&Err(server(500))), Verdict::Retry);
        assert_eq!(verdict(&Err(server(503))), Verdict::Retry);
        assert_eq!(
            verdict(&Err(ApiError::Network("offline".into()))),
            Verdict::Retry
        );
        assert_eq!(verdict(&Err(server(404))), Verdict::Done);
    }

    #[test]
    fn kept_until_crossed_off() {
        let dir = std::env::temp_dir().join(format!("zrzur-core-revoke-{}", std::process::id()));
        let paths = FixedPaths(dir.clone());
        let secure = MemorySecureStore::default();
        assert!(add(&paths, &secure, "https://api.zrzur.com", "S1", "T1"));
        assert!(add(&paths, &secure, "https://api.zrzur.com", "S2", "T2"));
        assert!(add(&paths, &secure, "https://api.zrzur.com", "S1", "T1"));
        let list = pending(&paths);
        assert_eq!(
            list.iter()
                .map(|p| p.session_id.as_str())
                .collect::<Vec<_>>(),
            ["S2", "S1"]
        );
        // the token is in the credential store, never in the file
        let file = std::fs::read_to_string(dir.join("pending-signouts.json")).unwrap();
        assert!(!file.contains("T1") && !file.contains("T2"));
        assert_eq!(secure.get(&token_entry("S1")).as_deref(), Some("T1"));
        remove(&paths, &secure, "S1");
        assert!(secure.get(&token_entry("S1")).is_none());
        assert_eq!(pending(&paths).len(), 1);
        remove(&paths, &secure, "S2");
        assert!(pending(&paths).is_empty());
        assert!(!dir.join("pending-signouts.json").exists());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn retried_until_a_final_answer() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        // a server that answers 503 once, then 401
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let hits = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let hits2 = hits.clone();
        tokio::spawn(async move {
            loop {
                let Ok((mut s, _)) = listener.accept().await else {
                    return;
                };
                let mut buf = vec![0u8; 4096];
                let _ = s.read(&mut buf).await;
                let n = hits2.fetch_add(1, Ordering::SeqCst);
                let status = if n == 0 {
                    "503 Service Unavailable"
                } else {
                    "401 Unauthorized"
                };
                let reply =
                    format!("HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                let _ = s.write_all(reply.as_bytes()).await;
            }
        });
        let dir =
            std::env::temp_dir().join(format!("zrzur-core-revoke-net-{}", std::process::id()));
        let paths = FixedPaths(dir.clone());
        let secure = MemorySecureStore::default();
        let api = format!("http://127.0.0.1:{port}");
        add(&paths, &secure, &api, "S9", "T9");
        retry_list(&paths, &secure, pending(&paths)).await;
        assert_eq!(pending(&paths).len(), 1, "503: kept");
        retry_list(&paths, &secure, pending(&paths)).await;
        assert!(pending(&paths).is_empty(), "401: dropped");
        assert!(secure.get(&token_entry("S9")).is_none());
        assert_eq!(hits.load(Ordering::SeqCst), 2);
        let _ = std::fs::remove_dir_all(dir);
    }
}

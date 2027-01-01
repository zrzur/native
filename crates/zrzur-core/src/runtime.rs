//! The core's one tokio runtime, shared by every app on top of it (the
//! desktop's GPUI bridge in `apps/desktop/src/runtime.rs`, the phone apps'
//! UniFFI shell in `zrzur-ffi`).
//!
//! Network work (REST, the events socket, uploads) runs here, off the UI
//! thread. Two worker threads: the work is I/O bound.

use std::future::Future;
use std::sync::OnceLock;

static RUNTIME: OnceLock<tokio::runtime::Runtime> = OnceLock::new();

/// The shared runtime, started on first use. Registers itself with
/// [`crate::api::set_runtime`], so a request awaited outside it (in a UI
/// executor's task) moves onto it instead of panicking "no reactor running".
pub fn runtime() -> &'static tokio::runtime::Runtime {
    let rt = RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            // (perf) API, gateway, pictures, e2ee and voice signalling share these:
            // two made a picture wait behind a large JSON answer
            .worker_threads(3)
            // (27.0.1 RAM) three workers keep pictures from waiting behind JSON;
            // blocking jobs (files, DNS) get a small pool that ends when idle
            .max_blocking_threads(8)
            .thread_name("zrzur-core")
            .enable_all()
            .build()
            .expect("zrzur-core: tokio runtime")
    });
    static REGISTERED: std::sync::Once = std::sync::Once::new();
    REGISTERED.call_once(|| crate::api::set_runtime(rt.handle().clone()));
    rt
}

/// Runs `future` on the runtime; the returned future can be awaited from
/// any executor. A panic inside becomes `Err(message)`, not a crash.
pub fn run<F, T>(future: F) -> impl Future<Output = Result<T, String>> + Send + 'static
where
    F: Future<Output = T> + Send + 'static,
    T: Send + 'static,
{
    let handle = runtime().spawn(future);
    async move { handle.await.map_err(|e| format!("task failed: {e}")) }
}

/// Fire and forget on the runtime.
pub fn spawn<F>(future: F)
where
    F: Future + Send + 'static,
    F::Output: Send + 'static,
{
    runtime().spawn(future);
}

/// Runs `future` to the end on the shared runtime and returns its output:
/// the `main` of a tool, a bot or an example (`fn main() { block_on(async { … }) }`).
/// Everything the core starts (socket, outbox, uploads) runs on the same
/// runtime. Do not call it from inside the runtime (from async code): await
/// the future there instead.
pub fn block_on<F: Future>(future: F) -> F::Output {
    runtime().block_on(future)
}

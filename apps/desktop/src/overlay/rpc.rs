//! The local RPC games and apps use to say what you do (the Tauri desktop
//! app's `activity/mod.rs` pipes): named pipes `\\.\pipe\zrzur-ipc-0..9`,
//! the first free one, local only (remote clients are refused). The
//! protocol is `rpc_protocol.rs`. Each connection reads on a thread of its
//! own and hands what changed to the app; an app's report is shown only
//! after the person allowed it (Settings, "Connected apps").
//!
//! Not ported: the common-name pipe of other chat apps (opt-in in the
//! Tauri app) and the browser extension's WebSocket.

use futures::channel::mpsc::UnboundedSender;

use super::rpc_protocol::DataActivity;

/// What a connection did
pub enum Event {
    Activity {
        conn: u64,
        client_id: String,
        pid: Option<u32>,
        activity: Option<Box<DataActivity>>,
    },
    Closed {
        conn: u64,
    },
    /// The browser extension paired (ws.rs); the origins to keep
    Paired {
        origins: Vec<String>,
    },
    /// The pairing code ran out of tries (ws.rs)
    PairingOver,
}

/// The listening pipe; stops when dropped
pub struct Server {
    #[cfg_attr(not(windows), allow(dead_code))]
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    #[cfg_attr(not(windows), allow(dead_code))]
    path: String,
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
        // wake the waiting listener so it sees the flag
        #[cfg(windows)]
        let _ = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&self.path);
        #[cfg(unix)]
        {
            let _ = std::os::unix::net::UnixStream::connect(&self.path);
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

#[cfg(windows)]
impl Server {
    pub fn start(tx: UnboundedSender<Event>) -> Option<Server> {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

        let stop = Arc::new(AtomicBool::new(false));
        // the first free name: another copy (or app) may hold the others
        let (path, first) = (0..10).find_map(|i| {
            let path = format!(r"\\.\pipe\zrzur-ipc-{i}");
            imp::create(&path, true).map(|h| (path, h))
        })?;
        log::info!("activity: apps can report on {path}");
        let (stop2, path2) = (stop.clone(), path.clone());
        let open = Arc::new(AtomicUsize::new(0));
        static NEXT: AtomicU64 = AtomicU64::new(1);
        std::thread::Builder::new()
            .name("activity-rpc".into())
            .spawn(move || {
                let mut pipe = Some(first);
                loop {
                    let h = match pipe.take().or_else(|| imp::create(&path2, false)) {
                        Some(h) => h,
                        None => return,
                    };
                    let connected = imp::wait(h);
                    if stop2.load(Ordering::Relaxed) {
                        imp::close(h);
                        return;
                    }
                    if !connected {
                        imp::close(h);
                        continue;
                    }
                    // a handful of apps at once is plenty
                    if open.load(Ordering::Relaxed) >= 8 {
                        imp::close(h);
                        continue;
                    }
                    open.fetch_add(1, Ordering::Relaxed);
                    let (tx, open2, stop3) = (tx.clone(), open.clone(), stop2.clone());
                    let conn = NEXT.fetch_add(1, Ordering::Relaxed);
                    // (secfix) the program at the other end, from the system
                    // (never the pid it claims)
                    let peer = crate::platform::pipe_security::client_pid(h as _);
                    let _ = std::thread::Builder::new()
                        .name("activity-rpc-app".into())
                        .spawn(move || {
                            serve(h, conn, peer, &tx, &stop3);
                            imp::close(h);
                            let _ = tx.unbounded_send(Event::Closed { conn });
                            open2.fetch_sub(1, Ordering::Relaxed);
                        });
                }
            })
            .ok()?;
        Some(Server { stop, path })
    }
}

/// (lane xplat) Linux and macOS: Unix sockets `zrzur-ipc-0..9` in the
/// user's run folder (`$XDG_RUNTIME_DIR`, else a 0700 folder in the
/// user's cache folder), the first free one, readable by
/// this user only
#[cfg(unix)]
impl Server {
    pub fn start(tx: UnboundedSender<Event>) -> Option<Server> {
        use std::os::unix::fs::PermissionsExt as _;
        use std::os::unix::net::{UnixListener, UnixStream};
        use std::path::PathBuf;
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

        // the user's own folder, never a shared /tmp
        let dir: PathBuf = crate::platform::instance::run_dir();
        let (path, listener) = (0..10).find_map(|i| {
            let path = dir.join(format!("zrzur-ipc-{i}"));
            // someone answers there: taken
            if UnixStream::connect(&path).is_ok() {
                return None;
            }
            let _ = std::fs::remove_file(&path);
            let l = UnixListener::bind(&path).ok()?;
            let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
            Some((path, l))
        })?;
        log::info!("activity: apps can report on {}", path.display());
        let stop = Arc::new(AtomicBool::new(false));
        let stop2 = stop.clone();
        let open = Arc::new(AtomicUsize::new(0));
        static NEXT: AtomicU64 = AtomicU64::new(1);
        std::thread::Builder::new()
            .name("activity-rpc".into())
            .spawn(move || {
                for stream in listener.incoming() {
                    if stop2.load(Ordering::Relaxed) {
                        return;
                    }
                    let Ok(stream) = stream else { continue };
                    // a handful of apps at once is plenty
                    if open.load(Ordering::Relaxed) >= 8 {
                        continue;
                    }
                    open.fetch_add(1, Ordering::Relaxed);
                    let (tx, open2, stop3) = (tx.clone(), open.clone(), stop2.clone());
                    let conn = NEXT.fetch_add(1, Ordering::Relaxed);
                    let _ = std::thread::Builder::new()
                        .name("activity-rpc-app".into())
                        .spawn(move || {
                            serve_stream(stream, conn, &tx, &stop3);
                            let _ = tx.unbounded_send(Event::Closed { conn });
                            open2.fetch_sub(1, Ordering::Relaxed);
                        });
                }
            })
            .ok()?;
        Some(Server {
            stop,
            path: path.to_string_lossy().into_owned(),
        })
    }
}

/// One app over a Unix socket: the same loop as `serve`
#[cfg(unix)]
fn serve_stream(
    mut s: std::os::unix::net::UnixStream,
    conn: u64,
    tx: &UnboundedSender<Event>,
    stop: &std::sync::atomic::AtomicBool,
) {
    use std::io::{Read as _, Write as _};

    use super::rpc_protocol::{Change, Connection, FrameReader, encode_frame};
    let mut reader = FrameReader::default();
    let mut c = Connection::new(false);
    let mut buf = vec![0u8; 8192];
    while !stop.load(std::sync::atomic::Ordering::Relaxed) {
        let n = match s.read(&mut buf) {
            Ok(0) | Err(_) => return,
            Ok(n) => n,
        };
        let frames = match reader.push(&buf[..n]) {
            Ok(f) => f,
            Err(_) => return,
        };
        for frame in frames {
            let step = c.receive(&frame);
            for out in &step.send {
                if s.write_all(&encode_frame(out.op, &out.data)).is_err() {
                    return;
                }
            }
            for ch in step.changes {
                if let Change::Activity {
                    client_id,
                    pid: _,
                    activity,
                } = ch
                {
                    // (secfix) never the extension's id here, and never the
                    // pid the client claims (not checked on this system)
                    if client_id == super::ws::EXTENSION_ID {
                        return;
                    }
                    let _ = tx.unbounded_send(Event::Activity {
                        conn,
                        client_id,
                        pid: None,
                        activity,
                    });
                }
            }
            if step.close {
                return;
            }
        }
    }
}

#[cfg(not(any(windows, unix)))]
impl Server {
    pub fn start(_tx: UnboundedSender<Event>) -> Option<Server> {
        None
    }
}

/// One app: frames in, answers out, changes to the app
#[cfg(windows)]
fn serve(
    h: isize,
    conn: u64,
    peer: Option<u32>,
    tx: &UnboundedSender<Event>,
    stop: &std::sync::atomic::AtomicBool,
) {
    use super::rpc_protocol::{Change, Connection, FrameReader, encode_frame};
    let mut reader = FrameReader::default();
    let mut c = Connection::new(false);
    let mut buf = vec![0u8; 8192];
    while !stop.load(std::sync::atomic::Ordering::Relaxed) {
        let Some(n) = imp::read(h, &mut buf) else {
            return;
        };
        let frames = match reader.push(&buf[..n]) {
            Ok(f) => f,
            Err(_) => return,
        };
        for frame in frames {
            let step = c.receive(&frame);
            for out in &step.send {
                if !imp::write(h, &encode_frame(out.op, &out.data)) {
                    return;
                }
            }
            for ch in step.changes {
                if let Change::Activity {
                    client_id,
                    pid,
                    activity,
                } = ch
                {
                    // (secfix) the browser extension speaks only through its
                    // paired socket (ws.rs), never on the pipe
                    if client_id == super::ws::EXTENSION_ID {
                        return;
                    }
                    if pid.is_some() && pid != peer {
                        log::debug!("activity: a pipe client claimed another program's pid");
                    }
                    let _ = tx.unbounded_send(Event::Activity {
                        conn,
                        client_id,
                        pid: peer,
                        activity,
                    });
                }
            }
            if step.close {
                return;
            }
        }
    }
}

#[cfg(windows)]
mod imp {
    use windows_sys::Win32::Foundation::{
        CloseHandle, ERROR_PIPE_CONNECTED, GetLastError, INVALID_HANDLE_VALUE,
    };
    use windows_sys::Win32::Storage::FileSystem::{PIPE_ACCESS_DUPLEX, ReadFile, WriteFile};
    use windows_sys::Win32::System::Pipes::{
        ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE,
        PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
    };

    const FILE_FLAG_FIRST_PIPE_INSTANCE: u32 = 0x0008_0000;

    /// A new instance of the pipe; `first`: fails when the name is taken
    pub fn create(path: &str, first: bool) -> Option<isize> {
        let name: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
        let security = crate::platform::pipe_security::OwnerOnly::new()?;
        let h = unsafe {
            CreateNamedPipeW(
                name.as_ptr(),
                PIPE_ACCESS_DUPLEX
                    | if first {
                        FILE_FLAG_FIRST_PIPE_INSTANCE
                    } else {
                        0
                    },
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                PIPE_UNLIMITED_INSTANCES,
                65536,
                65536,
                0,
                // (secfix) this user only, not the default DACL
                security.as_ptr(),
            )
        };
        if h == INVALID_HANDLE_VALUE || h.is_null() {
            None
        } else {
            Some(h as isize)
        }
    }

    /// Wait for an app to connect
    pub fn wait(h: isize) -> bool {
        unsafe {
            ConnectNamedPipe(h as _, std::ptr::null_mut()) != 0
                || GetLastError() == ERROR_PIPE_CONNECTED
        }
    }

    pub fn read(h: isize, buf: &mut [u8]) -> Option<usize> {
        let mut n = 0u32;
        let ok = unsafe {
            ReadFile(
                h as _,
                buf.as_mut_ptr(),
                buf.len() as u32,
                &mut n,
                std::ptr::null_mut(),
            )
        } != 0;
        (ok && n > 0).then_some(n as usize)
    }

    pub fn write(h: isize, data: &[u8]) -> bool {
        let mut n = 0u32;
        unsafe {
            WriteFile(
                h as _,
                data.as_ptr(),
                data.len() as u32,
                &mut n,
                std::ptr::null_mut(),
            ) != 0
        }
    }

    pub fn close(h: isize) {
        unsafe {
            DisconnectNamedPipe(h as _);
            CloseHandle(h as _);
        }
    }
}

//! One Zrzur at a time (the Tauri app's single-instance plugin). A second
//! start hands its `zrzur://` link (or just "come forward") to the running
//! app through a local named pipe and ends.
//!
//! Off in debug and measure builds, so parallel test lanes can each run
//! their own copy; `ZRZUR_MULTI_INSTANCE=1` turns it off in a release too.

use futures::channel::mpsc;

fn active() -> bool {
    cfg!(not(debug_assertions)) && std::env::var_os("ZRZUR_MULTI_INSTANCE").is_none()
}

/// What a second start sends: `open` or `open <link>`
fn message() -> String {
    match super::links::from_args() {
        Some(link) => format!("open {link}"),
        None => "open".into(),
    }
}

#[cfg(windows)]
mod imp {
    use std::io::Write as _;
    use std::sync::OnceLock;

    use futures::channel::mpsc;
    use windows_sys::Win32::Foundation::{
        CloseHandle, ERROR_ALREADY_EXISTS, ERROR_PIPE_CONNECTED, GetLastError, HANDLE,
        INVALID_HANDLE_VALUE,
    };
    use windows_sys::Win32::Storage::FileSystem::{PIPE_ACCESS_INBOUND, ReadFile};
    use windows_sys::Win32::System::Pipes::{
        ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE,
        PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
    };
    use windows_sys::Win32::System::Threading::CreateMutexW;

    use super::super::identity::{APP_ID, wide};

    /// Per user: the pipe namespace is shared by every session. (secfix)
    /// The user's SID, not the name (another account may share a name,
    /// and `%USERNAME%` can be set by anyone)
    fn user() -> String {
        super::super::pipe_security::user_sid().unwrap_or_else(|| {
            std::env::var("USERNAME")
                .unwrap_or_default()
                .chars()
                .filter(|c| c.is_ascii_alphanumeric())
                .take(32)
                .collect()
        })
    }

    fn pipe_name() -> String {
        format!("\\\\.\\pipe\\{APP_ID}.{}", user())
    }

    static OWNER: OnceLock<bool> = OnceLock::new();

    pub fn acquire(message: String) -> bool {
        *OWNER.get_or_init(|| {
            let name = wide(&format!("Local\\{APP_ID}.instance"));
            // kept open for the life of the process
            let mutex = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
            let exists = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
            if mutex.is_null() || !exists {
                return true;
            }
            for _ in 0..20 {
                // (secfix) the server may identify us, never act as us
                use std::os::windows::fs::OpenOptionsExt as _;
                const SECURITY_SQOS_PRESENT: u32 = 0x0010_0000;
                const SECURITY_IDENTIFICATION: u32 = 0x0001_0000;
                if let Ok(mut pipe) = std::fs::OpenOptions::new()
                    .write(true)
                    .security_qos_flags(SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION)
                    .open(pipe_name())
                {
                    let _ = pipe.write_all(message.as_bytes());
                    return false;
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            // the other copy does not answer (hung or ending): run anyway
            log::warn!("another Zrzur holds the lock but does not answer");
            true
        })
    }

    pub fn listen(tx: mpsc::UnboundedSender<String>) {
        let name = wide(&pipe_name());
        std::thread::Builder::new()
            .name("zrzur-instance".into())
            .spawn(move || {
                loop {
                    // (secfix) this user only (an explicit DACL, not the
                    // default one), and the first instance of the name: a pipe
                    // another account made first is never joined
                    const FILE_FLAG_FIRST_PIPE_INSTANCE: u32 = 0x0008_0000;
                    let security = super::super::pipe_security::OwnerOnly::new();
                    let Some(security) = security else {
                        log::warn!("single instance: no pipe security");
                        return;
                    };
                    let pipe: HANDLE = unsafe {
                        CreateNamedPipeW(
                            name.as_ptr(),
                            PIPE_ACCESS_INBOUND | FILE_FLAG_FIRST_PIPE_INSTANCE,
                            PIPE_TYPE_BYTE
                                | PIPE_READMODE_BYTE
                                | PIPE_WAIT
                                | PIPE_REJECT_REMOTE_CLIENTS,
                            PIPE_UNLIMITED_INSTANCES,
                            0,
                            4096,
                            0,
                            security.as_ptr(),
                        )
                    };
                    if pipe == INVALID_HANDLE_VALUE {
                        log::warn!("single instance: no pipe");
                        return;
                    }
                    let connected = unsafe { ConnectNamedPipe(pipe, std::ptr::null_mut()) } != 0
                        || unsafe { GetLastError() } == ERROR_PIPE_CONNECTED;
                    if connected {
                        let mut buf = vec![0u8; 2048];
                        let mut text = Vec::new();
                        loop {
                            let mut read = 0u32;
                            let ok = unsafe {
                                ReadFile(
                                    pipe,
                                    buf.as_mut_ptr(),
                                    buf.len() as u32,
                                    &mut read,
                                    std::ptr::null_mut(),
                                )
                            } != 0;
                            if !ok || read == 0 {
                                break;
                            }
                            text.extend_from_slice(&buf[..read as usize]);
                            if text.len() > 4096 {
                                break;
                            }
                        }
                        if let Ok(t) = String::from_utf8(text) {
                            if tx.unbounded_send(t).is_err() {
                                return;
                            }
                        }
                        unsafe { DisconnectNamedPipe(pipe) };
                    }
                    unsafe { CloseHandle(pipe) };
                }
            })
            .ok();
    }
}

/// The user's own folder for sockets: `$XDG_RUNTIME_DIR`, else a folder
/// of the app in the user's cache folder that only the user may open
/// (0700; on macOS the per-user `$TMPDIR`), never a shared `/tmp` (another
/// user could take the name first).
#[cfg(unix)]
pub(crate) fn run_dir() -> std::path::PathBuf {
    use std::os::unix::fs::PermissionsExt as _;
    if let Some(dir) = std::env::var_os("XDG_RUNTIME_DIR")
        .map(std::path::PathBuf::from)
        .filter(|d| d.is_dir())
    {
        return dir;
    }
    // macOS: `$TMPDIR` is already the user's own (0700, under /var/folders),
    // and where other apps look for these sockets
    if cfg!(target_os = "macos") {
        return std::env::temp_dir();
    }
    let dir = dirs::cache_dir()
        .or_else(|| dirs::home_dir().map(|h| h.join(".cache")))
        .unwrap_or_else(|| std::path::PathBuf::from("."))
        .join("zrzur-run");
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
    dir
}

/// (lane xplat) Linux and macOS: a Unix socket in the user's own run
/// folder ([`run_dir`]) is the lock
/// and the channel at once: a second start connects, writes its message
/// and ends; a socket nobody answers on is left over from a crash and is
/// replaced.
#[cfg(unix)]
mod imp {
    use std::io::{Read as _, Write as _};
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::path::PathBuf;
    use std::sync::{Mutex, OnceLock};

    use futures::channel::mpsc;

    use super::super::identity::APP_ID;

    pub(crate) fn socket_path() -> PathBuf {
        super::run_dir().join(format!("{APP_ID}.sock"))
    }

    static OWNER: OnceLock<bool> = OnceLock::new();
    static LISTENER: Mutex<Option<UnixListener>> = Mutex::new(None);

    pub fn acquire(message: String) -> bool {
        *OWNER.get_or_init(|| {
            let path = socket_path();
            if let Ok(mut s) = UnixStream::connect(&path) {
                let _ = s.write_all(message.as_bytes());
                return false;
            }
            // nobody answers: a socket left by a crash (or none at all)
            let _ = std::fs::remove_file(&path);
            match UnixListener::bind(&path) {
                Ok(l) => {
                    use std::os::unix::fs::PermissionsExt as _;
                    let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
                    *LISTENER.lock().unwrap_or_else(|e| e.into_inner()) = Some(l);
                }
                Err(e) => log::warn!("single instance: no socket ({e})"),
            }
            true
        })
    }

    /// The old copy still answers (a relaunch waits for it to end)
    pub fn other_running() -> bool {
        UnixStream::connect(socket_path()).is_ok()
    }

    pub fn listen(tx: mpsc::UnboundedSender<String>) {
        let Some(listener) = LISTENER.lock().unwrap_or_else(|e| e.into_inner()).take() else {
            return;
        };
        std::thread::Builder::new()
            .name("zrzur-instance".into())
            .spawn(move || {
                for stream in listener.incoming() {
                    let Ok(stream) = stream else { continue };
                    let mut text = Vec::new();
                    let _ = stream.take(4096).read_to_end(&mut text);
                    // an empty connection is only a "still running?" probe
                    if text.is_empty() {
                        continue;
                    }
                    if let Ok(t) = String::from_utf8(text) {
                        if tx.unbounded_send(t).is_err() {
                            return;
                        }
                    }
                }
            })
            .ok();
    }
}

#[cfg(unix)]
pub(crate) use imp::other_running;

#[cfg(not(any(windows, unix)))]
mod imp {
    use futures::channel::mpsc;
    pub fn acquire(_message: String) -> bool {
        true
    }
    pub fn listen(_tx: mpsc::UnboundedSender<String>) {}
}

/// `true` when this process is the one Zrzur (or the check is off).
pub fn acquire() -> bool {
    !active() || imp::acquire(message())
}

/// Messages from later starts (`open`, `open <link>`), when this process
/// holds the lock.
pub fn listen() -> Option<mpsc::UnboundedReceiver<String>> {
    if !active() {
        return None;
    }
    let (tx, rx) = mpsc::unbounded();
    imp::listen(tx);
    Some(rx)
}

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
        CloseHandle, ERROR_ALREADY_EXISTS, ERROR_PIPE_CONNECTED, GetLastError, HANDLE, INVALID_HANDLE_VALUE,
    };
    use windows_sys::Win32::Storage::FileSystem::{PIPE_ACCESS_INBOUND, ReadFile};
    use windows_sys::Win32::System::Pipes::{
        ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE,
        PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
    };
    use windows_sys::Win32::System::Threading::CreateMutexW;

    use super::super::identity::{APP_ID, wide};

    /// Per user: the pipe namespace is shared by every session
    fn user() -> String {
        std::env::var("USERNAME").unwrap_or_default().chars().filter(|c| c.is_ascii_alphanumeric()).take(32).collect()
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
                if let Ok(mut pipe) = std::fs::OpenOptions::new().write(true).open(pipe_name()) {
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
            .spawn(move || loop {
                let pipe: HANDLE = unsafe {
                    CreateNamedPipeW(
                        name.as_ptr(),
                        PIPE_ACCESS_INBOUND,
                        PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                        PIPE_UNLIMITED_INSTANCES,
                        0,
                        4096,
                        0,
                        std::ptr::null(),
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
                        let ok = unsafe { ReadFile(pipe, buf.as_mut_ptr(), buf.len() as u32, &mut read, std::ptr::null_mut()) } != 0;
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
            })
            .ok();
    }
}

#[cfg(not(windows))]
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

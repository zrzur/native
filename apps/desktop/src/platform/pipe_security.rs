//! (secfix) Named pipes only this user can open.
//!
//! Pipe names are shared by every session on the computer (a terminal
//! server, fast user switching), and a pipe made with no security
//! attributes gets the default DACL, which lets other accounts read it. The
//! app's pipes (single instance, activity RPC) are made with a DACL that
//! grants the user's own SID only, and named after that SID.

#![cfg(windows)]

use std::ffi::c_void;

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, LocalFree};
use windows_sys::Win32::Security::{
    GetTokenInformation, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER, TokenUser,
};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

#[link(name = "advapi32")]
unsafe extern "system" {
    fn ConvertSidToStringSidW(sid: *mut c_void, string_sid: *mut *mut u16) -> i32;
    fn ConvertStringSecurityDescriptorToSecurityDescriptorW(
        sddl: *const u16,
        revision: u32,
        descriptor: *mut *mut c_void,
        size: *mut u32,
    ) -> i32;
}

/// The SID of the user this process runs as (`S-1-5-21-…`).
pub fn user_sid() -> Option<String> {
    static SID: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    SID.get_or_init(|| unsafe {
        let mut token: HANDLE = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return None;
        }
        let mut len = 0u32;
        GetTokenInformation(token, TokenUser, std::ptr::null_mut(), 0, &mut len);
        let mut buf = vec![0u64; (len as usize).div_ceil(8).max(1)];
        let ok = GetTokenInformation(
            token,
            TokenUser,
            buf.as_mut_ptr() as *mut c_void,
            len,
            &mut len,
        ) != 0;
        CloseHandle(token);
        if !ok {
            return None;
        }
        let user = &*(buf.as_ptr() as *const TOKEN_USER);
        let mut text: *mut u16 = std::ptr::null_mut();
        if ConvertSidToStringSidW(user.User.Sid, &mut text) == 0 || text.is_null() {
            return None;
        }
        let n = (0..).take_while(|&i| *text.add(i) != 0).count();
        let sid = String::from_utf16_lossy(std::slice::from_raw_parts(text, n));
        LocalFree(text as _);
        // only what a SID is made of: safe in a pipe name
        sid.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
            .then_some(sid)
    })
    .clone()
}

/// Security attributes that grant the current user (by SID) full access
/// and nobody else; freed when dropped.
pub struct OwnerOnly {
    attrs: SECURITY_ATTRIBUTES,
}

// the descriptor is only read by the system while a pipe is created
unsafe impl Send for OwnerOnly {}

impl OwnerOnly {
    pub fn new() -> Option<OwnerOnly> {
        let sid = user_sid()?;
        // protected DACL: one entry, generic all, for this user
        let sddl: Vec<u16> = format!("D:P(A;;GA;;;{sid})")
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let mut descriptor: *mut c_void = std::ptr::null_mut();
        let ok = unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                sddl.as_ptr(),
                1,
                &mut descriptor,
                std::ptr::null_mut(),
            )
        } != 0;
        if !ok || descriptor.is_null() {
            return None;
        }
        Some(OwnerOnly {
            attrs: SECURITY_ATTRIBUTES {
                nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: descriptor,
                bInheritHandle: 0,
            },
        })
    }

    pub fn as_ptr(&self) -> *const SECURITY_ATTRIBUTES {
        &self.attrs
    }
}

impl Drop for OwnerOnly {
    fn drop(&mut self) {
        unsafe { LocalFree(self.attrs.lpSecurityDescriptor as _) };
    }
}

/// The process at the other end of a connected pipe (the pid a client
/// claims in its messages is not trusted).
pub fn client_pid(pipe: HANDLE) -> Option<u32> {
    let mut pid = 0u32;
    let ok =
        unsafe { windows_sys::Win32::System::Pipes::GetNamedPipeClientProcessId(pipe, &mut pid) }
            != 0;
    (ok && pid != 0).then_some(pid)
}

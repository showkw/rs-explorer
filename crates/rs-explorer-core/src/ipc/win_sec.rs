//! Shared Win32 security primitives: current-user SID queries, private non-inherited DACLs,
//! Fail-Closed handle owner & Named Pipe peer verification, and reparse-point defenses.

use std::io;
use std::path::Path;

#[cfg(windows)]
use std::ffi::c_void;

#[cfg(windows)]
pub const SE_FILE_OBJECT: u32 = 1;

pub use super::win_sec_acl::has_reparse_point_in_chain;
#[cfg(windows)]
pub use super::win_sec_acl::{verify_handle_private_dacl, windows_root_dir, windows_system32_dir};

#[cfg(windows)]
#[link(name = "advapi32")]
unsafe extern "system" {
    fn ConvertSidToStringSidW(sid: *const c_void, string_sid: *mut *mut u16) -> i32;
    fn ConvertStringSecurityDescriptorToSecurityDescriptorW(
        string_sd: *const u16,
        revision: u32,
        sd: *mut *mut c_void,
        sd_size: *mut u32,
    ) -> i32;
    fn GetSecurityInfo(
        handle: *mut c_void,
        object_type: u32,
        security_info: u32,
        ppsid_owner: *mut *mut c_void,
        ppsid_group: *mut *mut c_void,
        ppdacl: *mut *mut c_void,
        ppsacl: *mut *mut c_void,
        pp_sd: *mut *mut c_void,
    ) -> u32;
    fn EqualSid(sid1: *const c_void, sid2: *const c_void) -> i32;
}

#[cfg(windows)]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn LocalFree(hmem: *mut c_void) -> *mut c_void;
    fn GetNamedPipeServerProcessId(pipe: *mut c_void, server_pid: *mut u32) -> i32;
}

#[cfg(windows)]
pub(crate) struct WinHandle(pub(crate) windows::Win32::Foundation::HANDLE);

#[cfg(windows)]
impl Drop for WinHandle {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: Closes owned Win32 kernel handle on scope exit.
            let _ = unsafe { windows::Win32::Foundation::CloseHandle(self.0) };
        }
    }
}

#[cfg(windows)]
pub(crate) struct LocalMemGuard(pub(crate) *mut c_void);

#[cfg(windows)]
impl Drop for LocalMemGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: Frees Win32 buffer allocated by `ConvertSidToStringSidW`,
            // `ConvertStringSecurityDescriptorToSecurityDescriptorW`, or `GetSecurityInfo`.
            let _ = unsafe { LocalFree(self.0) };
        }
    }
}

/// Owned private Windows `SECURITY_DESCRIPTOR` + `SECURITY_ATTRIBUTES` granting access ONLY to
/// the current user SID and `SYSTEM` with a protected (non-inherited) DACL.
#[cfg(windows)]
pub struct PrivateSecurityDescriptor {
    sd: *mut c_void,
    sa: windows::Win32::Security::SECURITY_ATTRIBUTES,
}

#[cfg(windows)]
impl PrivateSecurityDescriptor {
    /// Protected non-inherited DACL for local Named Pipes (`SYSTEM` + current user SID only).
    pub fn for_current_user_pipe() -> Option<Self> {
        let sid = current_user_sid_string()?;
        Self::from_sddl(&format!("D:P(A;;GA;;;SY)(A;;GA;;;{sid})"))
    }

    /// Protected non-inherited DACL for private cache directories (`SYSTEM` + current user SID)
    /// with explicit owner `O:{sid}` so elevated admins remain owner-consistent.
    pub fn for_current_user_dir() -> Option<Self> {
        let sid = current_user_sid_string()?;
        Self::from_sddl(&format!("O:{sid}D:P(A;OICI;FA;;;SY)(A;OICI;FA;;;{sid})"))
    }

    fn from_sddl(sddl: &str) -> Option<Self> {
        use std::os::windows::ffi::OsStrExt;
        use windows::Win32::Security::SECURITY_ATTRIBUTES;

        const SDDL_REVISION_1: u32 = 1;
        let wide: Vec<u16> = std::ffi::OsStr::new(sddl)
            .encode_wide()
            .chain(Some(0))
            .collect();
        let mut sd: *mut c_void = std::ptr::null_mut();
        // SAFETY: `wide` is NUL-terminated SDDL; `sd` is freed in `Drop` via `LocalFree`.
        let ok = unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                wide.as_ptr(),
                SDDL_REVISION_1,
                &mut sd,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 || sd.is_null() {
            return None;
        }
        let sa = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: sd,
            bInheritHandle: windows::core::BOOL(0),
        };
        Some(Self { sd, sa })
    }

    #[must_use]
    pub fn as_security_attributes(&self) -> *const windows::Win32::Security::SECURITY_ATTRIBUTES {
        &self.sa
    }
}

#[cfg(windows)]
impl Drop for PrivateSecurityDescriptor {
    fn drop(&mut self) {
        if !self.sd.is_null() {
            // SAFETY: Releases `sd` allocated by `ConvertStringSecurityDescriptorToSecurityDescriptorW`.
            let _ = unsafe { LocalFree(self.sd) };
            self.sd = std::ptr::null_mut();
        }
    }
}

/// Query current process token user SID raw bytes and Terminal Services session ID.
#[cfg(windows)]
#[must_use]
pub fn current_token_sid_and_session() -> (Vec<u8>, u32) {
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Security::TOKEN_QUERY;
    use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    let mut token = HANDLE::default();
    // SAFETY: Opens current process token read-only for `TokenUser` SID & `TokenSessionId`.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) }.is_err() {
        return (Vec::new(), 0);
    }
    let guard = WinHandle(token);
    let sid = query_token_sid_bytes(guard.0);
    let session_id = query_token_session_id(guard.0).unwrap_or(0);
    (sid, session_id)
}

#[cfg(not(windows))]
#[must_use]
pub fn current_token_sid_and_session() -> (Vec<u8>, u32) {
    (Vec::new(), 0)
}

/// Return the canonical SDDL string SID (`S-1-5-21-...`) of the current process token user.
#[cfg(windows)]
#[must_use]
pub fn current_user_sid_string() -> Option<String> {
    let (sid_bytes, _) = current_token_sid_and_session();
    if sid_bytes.is_empty() {
        return None;
    }
    let mut ptr: *mut u16 = std::ptr::null_mut();
    // SAFETY: `sid_bytes` holds a valid Win32 binary SID returned by `GetTokenInformation`.
    let ok = unsafe { ConvertSidToStringSidW(sid_bytes.as_ptr().cast(), &mut ptr) };
    if ok == 0 || ptr.is_null() {
        return None;
    }
    let _guard = LocalMemGuard(ptr.cast());
    let mut len = 0usize;
    // SAFETY: `ConvertSidToStringSidW` guarantees a NUL-terminated UTF-16 string.
    while unsafe { *ptr.add(len) } != 0 && len < 256 {
        len += 1;
    }
    // SAFETY: Valid slice of `len` UTF-16 units before the NUL terminator.
    let s = String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(ptr, len) });
    (!s.is_empty() && s.starts_with("S-1-")).then_some(s)
}

#[cfg(not(windows))]
#[must_use]
pub fn current_user_sid_string() -> Option<String> {
    None
}

/// Privacy-safe 16-hex-char FNV-1a hash of the current process token SID (never exposes username).
#[must_use]
pub fn current_user_sid_hash_hex() -> Option<String> {
    let (sid_bytes, _) = current_token_sid_and_session();
    if sid_bytes.is_empty() {
        return None;
    }
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in sid_bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    Some(format!("{h:016x}"))
}

#[cfg(windows)]
pub(crate) fn query_token_session_id(token: windows::Win32::Foundation::HANDLE) -> Option<u32> {
    use windows::Win32::Security::{GetTokenInformation, TokenSessionId};

    let mut session_id = 0u32;
    let mut returned = 0u32;
    // SAFETY: Reads exact `DWORD` Terminal Services session ID from the security token.
    unsafe {
        GetTokenInformation(
            token,
            TokenSessionId,
            Some((&mut session_id as *mut u32).cast()),
            std::mem::size_of::<u32>() as u32,
            &mut returned,
        )
    }
    .ok()
    .map(|()| session_id)
}

#[cfg(windows)]
pub(crate) fn query_token_sid_bytes(token: windows::Win32::Foundation::HANDLE) -> Vec<u8> {
    use windows::Win32::Security::{GetLengthSid, GetTokenInformation, TOKEN_USER, TokenUser};

    let mut needed = 0u32;
    // SAFETY: First call queries required buffer size for `TOKEN_USER`.
    let _ = unsafe { GetTokenInformation(token, TokenUser, None, 0, &mut needed) };
    if needed < std::mem::size_of::<TOKEN_USER>() as u32 || needed > 4096 {
        return Vec::new();
    }
    let words = (needed as usize).div_ceil(std::mem::size_of::<usize>());
    let mut buf = vec![0usize; words];
    let byte_cap = (words * std::mem::size_of::<usize>()) as u32;
    // SAFETY: `buf` is pointer-aligned (`usize`) and >= `needed` bytes for `TOKEN_USER`.
    if unsafe {
        GetTokenInformation(
            token,
            TokenUser,
            Some(buf.as_mut_ptr().cast()),
            byte_cap,
            &mut needed,
        )
    }
    .is_err()
    {
        return Vec::new();
    }
    // SAFETY: `buf` is `usize`-aligned and initialized with a valid `TOKEN_USER`.
    let user = unsafe { &*(buf.as_ptr().cast::<TOKEN_USER>()) };
    if user.User.Sid.is_invalid() {
        return Vec::new();
    }
    // SAFETY: `user.User.Sid` is valid for the lifetime of `buf`.
    let sid_len = unsafe { GetLengthSid(user.User.Sid) } as usize;
    if sid_len == 0 || sid_len > 256 {
        return Vec::new();
    }
    // SAFETY: Copies raw SID bytes strictly within `sid_len`.
    unsafe { std::slice::from_raw_parts(user.User.Sid.0.cast::<u8>(), sid_len) }.to_vec()
}

#[cfg(windows)]
pub(crate) fn current_token_owner_sid_bytes() -> Vec<u8> {
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Security::{
        GetLengthSid, GetTokenInformation, TOKEN_OWNER, TOKEN_QUERY, TokenOwner,
    };
    use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    let mut token = HANDLE::default();
    // SAFETY: Opens current process token read-only for `TokenOwner` (supports elevated admins).
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) }.is_err() {
        return Vec::new();
    }
    let guard = WinHandle(token);
    let mut needed = 0u32;
    // SAFETY: Queries required buffer size for `TOKEN_OWNER`.
    let _ = unsafe { GetTokenInformation(guard.0, TokenOwner, None, 0, &mut needed) };
    if needed < std::mem::size_of::<TOKEN_OWNER>() as u32 || needed > 4096 {
        return Vec::new();
    }
    let words = (needed as usize).div_ceil(std::mem::size_of::<usize>());
    let mut buf = vec![0usize; words];
    let byte_cap = (words * std::mem::size_of::<usize>()) as u32;
    // SAFETY: `buf` is pointer-aligned (`usize`) and >= `needed` bytes for `TOKEN_OWNER`.
    if unsafe {
        GetTokenInformation(
            guard.0,
            TokenOwner,
            Some(buf.as_mut_ptr().cast()),
            byte_cap,
            &mut needed,
        )
    }
    .is_err()
    {
        return Vec::new();
    }
    // SAFETY: `buf` is `usize`-aligned and initialized with a valid `TOKEN_OWNER`.
    let owner = unsafe { &*(buf.as_ptr().cast::<TOKEN_OWNER>()) };
    if owner.Owner.is_invalid() {
        return Vec::new();
    }
    // SAFETY: `owner.Owner` is valid for the lifetime of `buf`.
    let sid_len = unsafe { GetLengthSid(owner.Owner) } as usize;
    if sid_len == 0 || sid_len > 256 {
        return Vec::new();
    }
    // SAFETY: Copies raw SID bytes strictly within `sid_len`.
    unsafe { std::slice::from_raw_parts(owner.Owner.0.cast::<u8>(), sid_len) }.to_vec()
}

/// Fail-Closed verification that `pid` belongs to the exact same Windows user SID and session.
#[cfg(windows)]
#[must_use]
pub fn verify_pid_same_user_and_session(pid: u32, my_sid: &[u8], my_session: u32) -> bool {
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Security::TOKEN_QUERY;
    use windows::Win32::System::Threading::{
        OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
    };

    if pid == 0 || my_sid.is_empty() {
        return false;
    }
    // SAFETY: Opens target process solely for limited token SID & session verification.
    let Ok(proc_raw) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) })
    else {
        return false;
    };
    let proc_guard = WinHandle(proc_raw);
    let mut tok = HANDLE::default();
    // SAFETY: Opens process token read-only to confirm identical user SID and login session ID.
    if unsafe { OpenProcessToken(proc_guard.0, TOKEN_QUERY, &mut tok) }.is_err() {
        return false;
    }
    let tok_guard = WinHandle(tok);
    let peer_sid = query_token_sid_bytes(tok_guard.0);
    let peer_session = query_token_session_id(tok_guard.0);
    !peer_sid.is_empty() && peer_sid == my_sid && peer_session == Some(my_session)
}

/// Fail-Closed server-side Named Pipe client check.
#[cfg(windows)]
#[must_use]
pub fn verify_pipe_client_peer(
    pipe: windows::Win32::Foundation::HANDLE,
    my_sid: &[u8],
    my_session: u32,
) -> bool {
    use windows::Win32::System::Pipes::GetNamedPipeClientProcessId;
    let mut client_pid = 0u32;
    // SAFETY: Queries client PID connected to our local Named Pipe.
    if unsafe { GetNamedPipeClientProcessId(pipe, &mut client_pid) }.is_err() {
        return false;
    }
    verify_pid_same_user_and_session(client_pid, my_sid, my_session)
}

/// Fail-Closed client-side Named Pipe server check preventing Pipe Squatting & DoS.
#[cfg(windows)]
#[must_use]
pub fn verify_pipe_server_peer(
    pipe: windows::Win32::Foundation::HANDLE,
    my_sid: &[u8],
    my_session: u32,
) -> bool {
    let mut server_pid = 0u32;
    // SAFETY: Queries server PID owning the connected local Named Pipe handle.
    let ok = unsafe { GetNamedPipeServerProcessId(pipe.0, &mut server_pid) };
    if ok == 0 {
        return false;
    }
    verify_pid_same_user_and_session(server_pid, my_sid, my_session)
}

/// Fail-Closed verification that an opened kernel/file handle's Owner SID equals the current user
/// (or the current token's default `TokenOwner`, e.g. `Administrators` under elevated runs).
#[cfg(windows)]
#[must_use]
pub fn verify_handle_owned_by_current_user(
    handle: std::os::windows::io::BorrowedHandle<'_>,
    object_type: u32,
) -> bool {
    use std::os::windows::io::AsRawHandle;
    const OWNER_SECURITY_INFORMATION: u32 = 0x0000_0001;
    let handle_raw = handle.as_raw_handle();
    let (my_sid, _) = current_token_sid_and_session();
    if my_sid.is_empty() || handle_raw.is_null() {
        return false;
    }
    let owner_fallback = current_token_owner_sid_bytes();
    let mut owner_sid: *mut c_void = std::ptr::null_mut();
    let mut sd: *mut c_void = std::ptr::null_mut();
    // SAFETY: Queries owner SID of the already-opened handle (TOCTOU-free); frees `sd` via RAII.
    let status = unsafe {
        GetSecurityInfo(
            handle_raw,
            object_type,
            OWNER_SECURITY_INFORMATION,
            &mut owner_sid,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut sd,
        )
    };
    let _sd_guard = LocalMemGuard(sd);
    if status != 0 || owner_sid.is_null() {
        return false;
    }
    // SAFETY: `owner_sid` is valid for `_sd_guard`; `my_sid` is a valid binary SID.
    let matches_user = unsafe { EqualSid(owner_sid, my_sid.as_ptr().cast()) != 0 };
    let matches_token_owner = if owner_fallback.is_empty() {
        false
    } else {
        // SAFETY: `owner_sid` is valid for `_sd_guard`; `owner_fallback` is a valid binary SID.
        unsafe { EqualSid(owner_sid, owner_fallback.as_ptr().cast()) != 0 }
    };
    matches_user || matches_token_owner
}

/// Returns `true` if `path` exists as an NTFS symlink, mount point, or junction reparse point.
#[cfg(windows)]
#[must_use]
pub fn is_reparse_point_path(path: &Path) -> bool {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_REPARSE_POINT, GetFileAttributesW, INVALID_FILE_ATTRIBUTES,
    };
    use windows::core::PCWSTR;

    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    // SAFETY: `wide` is NUL-terminated UTF-16.
    let attrs = unsafe { GetFileAttributesW(PCWSTR(wide.as_ptr())) };
    attrs != INVALID_FILE_ATTRIBUTES && (attrs & FILE_ATTRIBUTE_REPARSE_POINT.0) != 0
}

#[cfg(not(windows))]
#[must_use]
pub fn is_reparse_point_path(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink())
}

/// Ensure `dir` exists as a private, non-reparse directory owned by the current user with a
/// protected non-inherited DACL (`SYSTEM` + current user SID only). Fails closed if another user
/// pre-created the directory or planted a junction/symlink.
#[cfg(windows)]
pub fn create_private_directory(dir: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
    use windows::Win32::Storage::FileSystem::{
        CreateDirectoryW, CreateFileW, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT,
        FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_DELETE,
        FILE_SHARE_READ, FILE_SHARE_WRITE, GetFileInformationByHandle, OPEN_EXISTING, READ_CONTROL,
    };
    use windows::core::PCWSTR;

    let sd = PrivateSecurityDescriptor::for_current_user_dir().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::PermissionDenied,
            "Failed to build private user-only security descriptor",
        )
    })?;
    let wide: Vec<u16> = dir.as_os_str().encode_wide().chain(Some(0)).collect();
    // SAFETY: `wide` is NUL-terminated UTF-16; `sd` lives across `CreateDirectoryW`.
    let create_res =
        unsafe { CreateDirectoryW(PCWSTR(wide.as_ptr()), Some(sd.as_security_attributes())) };
    if let Err(err) = create_res {
        // SAFETY: Immediate Win32 error check after `CreateDirectoryW`.
        if unsafe { GetLastError() } != ERROR_ALREADY_EXISTS {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                err.to_string(),
            ));
        }
    }

    // Open handle without following reparse points and verify both non-reparse directory and Owner SID.
    // SAFETY: Opens directory handle read-only without following symlinks/junctions.
    let h = unsafe {
        CreateFileW(
            PCWSTR(wide.as_ptr()),
            READ_CONTROL.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
            None,
        )
    }
    .map_err(|e| io::Error::new(io::ErrorKind::PermissionDenied, e.to_string()))?;
    let guard = WinHandle(h);

    let mut info = Default::default();
    // SAFETY: Queries attributes of the opened directory handle.
    unsafe { GetFileInformationByHandle(guard.0, &mut info) }
        .map_err(|e| io::Error::new(io::ErrorKind::PermissionDenied, e.to_string()))?;
    let attrs = info.dwFileAttributes;
    if (attrs & FILE_ATTRIBUTE_DIRECTORY.0) == 0 || (attrs & FILE_ATTRIBUTE_REPARSE_POINT.0) != 0 {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "Refusing to use symlink/reparse point as private cache directory",
        ));
    }
    // SAFETY: `guard.0.0` is an open Win32 directory handle valid for the lifetime of `guard`.
    let borrowed = unsafe { std::os::windows::io::BorrowedHandle::borrow_raw(guard.0.0) };
    if !verify_handle_owned_by_current_user(borrowed, SE_FILE_OBJECT) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "Refusing to use cache directory not owned by current user SID",
        ));
    }
    if !verify_handle_private_dacl(borrowed, SE_FILE_OBJECT, true) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "Refusing to use cache directory without protected user-only DACL",
        ));
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn create_private_directory(dir: &Path) -> io::Result<()> {
    std::fs::create_dir_all(dir)
}

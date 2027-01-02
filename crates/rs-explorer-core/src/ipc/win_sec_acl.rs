//! Win32 DACL protection inspection, ancestor reparse-point chain checks, and trusted
//! kernel system-directory lookups (`GetSystemDirectoryW` / `GetWindowsDirectoryW`).

use std::path::Path;

#[cfg(windows)]
use std::ffi::c_void;

use super::win_sec::is_reparse_point_path;
#[cfg(windows)]
use super::win_sec::{LocalMemGuard, current_token_owner_sid_bytes, current_token_sid_and_session};

#[cfg(windows)]
#[link(name = "advapi32")]
unsafe extern "system" {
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
    fn GetSecurityDescriptorControl(
        sd: *const c_void,
        control: *mut u16,
        revision: *mut u32,
    ) -> i32;
    fn GetAclInformation(
        acl: *const c_void,
        info: *mut c_void,
        info_len: u32,
        info_class: u32,
    ) -> i32;
    fn GetAce(acl: *const c_void, ace_index: u32, pace: *mut *mut c_void) -> i32;
    fn EqualSid(sid1: *const c_void, sid2: *const c_void) -> i32;
}

#[cfg(windows)]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetSystemDirectoryW(buf: *mut u16, size: u32) -> u32;
    fn GetWindowsDirectoryW(buf: *mut u16, size: u32) -> u32;
}

/// Fail-Closed check that an opened handle has a non-empty DACL granting access ONLY to
/// `SYSTEM` (`S-1-5-18`) and the current user/token-owner SID; when `require_protected` is `true`,
/// also requires `SE_DACL_PROTECTED` (used on private cache directories to block parent ACL inheritance).
#[cfg(windows)]
#[must_use]
pub fn verify_handle_private_dacl(
    handle: std::os::windows::io::BorrowedHandle<'_>,
    object_type: u32,
    require_protected: bool,
) -> bool {
    use std::os::windows::io::AsRawHandle;
    const DACL_SECURITY_INFORMATION: u32 = 0x0000_0004;
    const SE_DACL_PRESENT: u16 = 0x0004;
    const SE_DACL_PROTECTED: u16 = 0x1000;
    const ACL_SIZE_INFORMATION: u32 = 2;
    const ACCESS_ALLOWED_ACE_TYPE: u8 = 0;

    #[repr(C)]
    struct AclSizeInfo {
        ace_count: u32,
        acl_bytes_in_use: u32,
        acl_bytes_free: u32,
    }
    #[repr(C)]
    struct AceHeader {
        ace_type: u8,
        ace_flags: u8,
        ace_size: u16,
    }
    #[repr(C, align(4))]
    struct AlignedSystemSid([u8; 12]);
    // Well-known `NT AUTHORITY\SYSTEM` binary SID (`S-1-5-18`).
    const SYSTEM_SID: AlignedSystemSid = AlignedSystemSid([1, 1, 0, 0, 0, 0, 0, 5, 18, 0, 0, 0]);

    let handle_raw = handle.as_raw_handle();
    let (my_sid, _) = current_token_sid_and_session();
    if my_sid.is_empty() || handle_raw.is_null() {
        return false;
    }
    let owner_sid = current_token_owner_sid_bytes();
    let mut dacl: *mut c_void = std::ptr::null_mut();
    let mut sd: *mut c_void = std::ptr::null_mut();
    // SAFETY: Queries DACL on already-opened handle; frees `sd` via RAII.
    let status = unsafe {
        GetSecurityInfo(
            handle_raw,
            object_type,
            DACL_SECURITY_INFORMATION,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut dacl,
            std::ptr::null_mut(),
            &mut sd,
        )
    };
    let _sd_guard = LocalMemGuard(sd);
    if status != 0 || sd.is_null() || dacl.is_null() {
        return false;
    }
    let mut control = 0u16;
    let mut rev = 0u32;
    // SAFETY: `sd` is a valid security descriptor owned by `_sd_guard`.
    if unsafe { GetSecurityDescriptorControl(sd, &mut control, &mut rev) } == 0
        || (control & SE_DACL_PRESENT) == 0
        || (require_protected && (control & SE_DACL_PROTECTED) == 0)
    {
        return false;
    }
    let mut info = AclSizeInfo {
        ace_count: 0,
        acl_bytes_in_use: 0,
        acl_bytes_free: 0,
    };
    // SAFETY: Reads exact `ACL_SIZE_INFORMATION` of `dacl`.
    if unsafe {
        GetAclInformation(
            dacl,
            (&mut info as *mut AclSizeInfo).cast(),
            std::mem::size_of::<AclSizeInfo>() as u32,
            ACL_SIZE_INFORMATION,
        )
    } == 0
        || info.ace_count == 0
    {
        return false;
    }
    for i in 0..info.ace_count {
        let mut ace_ptr: *mut c_void = std::ptr::null_mut();
        // SAFETY: `i < info.ace_count` is strictly in-bounds for `dacl`.
        if unsafe { GetAce(dacl, i, &mut ace_ptr) } == 0 || ace_ptr.is_null() {
            return false;
        }
        // SAFETY: Every ACE starts with `ACE_HEADER` followed by `ACCESS_MASK` (4B) and `SidStart`.
        let hdr = unsafe { &*(ace_ptr.cast::<AceHeader>()) };
        if hdr.ace_type != ACCESS_ALLOWED_ACE_TYPE || (hdr.ace_size as usize) < 16 {
            return false;
        }
        // SAFETY: `SidStart` lies at byte offset 8 inside `ACCESS_ALLOWED_ACE` (`ace_size >= 16`).
        let ace_sid = unsafe { ace_ptr.cast::<u8>().add(8).cast::<c_void>() };
        // SAFETY: Compares `ace_sid` against aligned `SYSTEM_SID`, `my_sid`, and `owner_sid`.
        let allowed = unsafe {
            EqualSid(ace_sid, SYSTEM_SID.0.as_ptr().cast()) != 0
                || EqualSid(ace_sid, my_sid.as_ptr().cast()) != 0
                || (!owner_sid.is_empty() && EqualSid(ace_sid, owner_sid.as_ptr().cast()) != 0)
        };
        if !allowed {
            return false;
        }
    }
    true
}

/// Returns `true` if `path` or any non-root ancestor in its path chain is an NTFS reparse point.
#[must_use]
pub fn has_reparse_point_in_chain(path: &Path) -> bool {
    for anc in path.ancestors() {
        if anc.parent().is_some() && is_reparse_point_path(anc) {
            return true;
        }
    }
    false
}

/// Trusted Windows `System32` directory queried directly from Win32 `GetSystemDirectoryW`
/// (immune to mutable `%SystemRoot%` / `%WINDIR%` environment tampering).
#[cfg(windows)]
#[must_use]
pub fn windows_system32_dir() -> Option<std::path::PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    let mut buf = vec![0u16; 512];
    // SAFETY: Queries trusted kernel System32 directory into fixed UTF-16 buffer.
    let len = unsafe { GetSystemDirectoryW(buf.as_mut_ptr(), buf.len() as u32) } as usize;
    if len == 0 || len >= buf.len() {
        return None;
    }
    Some(std::path::PathBuf::from(std::ffi::OsString::from_wide(
        &buf[..len],
    )))
}

/// Trusted Windows root directory queried directly from Win32 `GetWindowsDirectoryW`.
#[cfg(windows)]
#[must_use]
pub fn windows_root_dir() -> Option<std::path::PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    let mut buf = vec![0u16; 512];
    // SAFETY: Queries trusted kernel Windows directory into fixed UTF-16 buffer.
    let len = unsafe { GetWindowsDirectoryW(buf.as_mut_ptr(), buf.len() as u32) } as usize;
    if len == 0 || len >= buf.len() {
        return None;
    }
    Some(std::path::PathBuf::from(std::ffi::OsString::from_wide(
        &buf[..len],
    )))
}

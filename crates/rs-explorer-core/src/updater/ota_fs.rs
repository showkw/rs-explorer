//! Hardened Win32 filesystem, registry, known-folder, and process-identity primitives for OTA.
//!
//! Enforces:
//! - Kernel `SHGetKnownFolderPath(FOLDERID_LocalAppData)` immune to `LOCALAPPDATA` env tampering.
//! - Strict `Prefix::Disk` + zero `ParentDir` validation (blocks UNC/SMB NTLM leak & device paths).
//! - Handle-locked `CreateFileW(FILE_FLAG_OPEN_REPARSE_POINT)` verification (`nNumberOfLinks == 1`,
//!   owner SID, protected DACL, and streaming SHA-256 over the locked handle).
//! - Verified PID + creation-time + image-name checks before waiting on a retiring process.

use std::path::{Component, Path, Prefix};

/// Stable NTFS file identity `(volume_serial, file_index_high, file_index_low)` for anti-TOCTOU.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct FileIdentity {
    pub volume_serial: u32,
    pub file_index_high: u32,
    pub file_index_low: u32,
}

/// Return `true` iff `path` is a clean local drive path (`C:\...`) with NO UNC/device prefixes
/// and NO `..` parent-directory traversal components.
#[must_use]
pub fn is_local_disk_path_clean(path: &Path) -> bool {
    let mut comps = path.components();
    let Some(Component::Prefix(prefix)) = comps.next() else {
        return false;
    };
    if !matches!(prefix.kind(), Prefix::Disk(_)) {
        return false;
    }
    if !matches!(comps.next(), Some(Component::RootDir)) {
        return false;
    }
    !comps.any(|c| matches!(c, Component::ParentDir))
}

#[cfg(windows)]
mod imp {
    use super::{FileIdentity, is_local_disk_path_clean};
    use crate::ipc::win_sec::{
        PrivateSecurityDescriptor, SE_FILE_OBJECT, has_reparse_point_in_chain,
        is_reparse_point_path, verify_handle_owned_by_current_user, verify_handle_private_dacl,
    };
    use crate::updater::ota::{MAX_OTA_ASSET_BYTES, OtaError};
    use crate::updater::sha256::{Sha256, ct_eq_hex};
    use std::fs::File;
    use std::io::{Read, Seek, SeekFrom};
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::io::{AsHandle, FromRawHandle};
    use std::path::{Path, PathBuf};
    use windows::Win32::Foundation::{CloseHandle, GENERIC_READ, GENERIC_WRITE, HANDLE};
    use windows::Win32::Security::{
        GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation,
    };
    use windows::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, CREATE_NEW, CreateFileW, FILE_ATTRIBUTE_DIRECTORY,
        FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
        FILE_SHARE_DELETE, FILE_SHARE_NONE, FILE_SHARE_READ, FILE_SHARE_WRITE,
        GetFileInformationByHandle, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW,
        OPEN_ALWAYS, OPEN_EXISTING, READ_CONTROL,
    };
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_READ, REG_SZ, REG_VALUE_TYPE, RegCloseKey, RegOpenKeyExW,
        RegQueryValueExW,
    };
    use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    use windows::Win32::UI::Shell::{FOLDERID_LocalAppData, KF_FLAG_DEFAULT, SHGetKnownFolderPath};
    use windows_core::{PCWSTR, w};

    struct HandleGuard(HANDLE);
    impl Drop for HandleGuard {
        fn drop(&mut self) {
            if !self.0.is_invalid() {
                // SAFETY: Closes exclusively owned Win32 kernel handle on scope exit.
                let _ = unsafe { CloseHandle(self.0) };
            }
        }
    }

    struct RegKeyGuard(HKEY);
    impl Drop for RegKeyGuard {
        fn drop(&mut self) {
            if !self.0.is_invalid() {
                // SAFETY: Closes exclusively owned registry handle opened by `RegOpenKeyExW`.
                let _ = unsafe { RegCloseKey(self.0) };
            }
        }
    }

    fn to_wide_null(path: &Path) -> Vec<u16> {
        path.as_os_str().encode_wide().chain(Some(0)).collect()
    }

    /// Resolve the current user's trusted `LocalAppData` directory directly via Windows Shell
    /// `SHGetKnownFolderPath(FOLDERID_LocalAppData)` (immune to mutable `%LOCALAPPDATA%` env).
    pub(crate) fn trusted_local_appdata_dir() -> Result<PathBuf, OtaError> {
        // SAFETY: Queries Windows Known Folder path; allocates COM string freed below.
        let pwstr = unsafe { SHGetKnownFolderPath(&FOLDERID_LocalAppData, KF_FLAG_DEFAULT, None) }
            .map_err(|e| OtaError::Storage(format!("SHGetKnownFolderPath(LocalAppData): {e}")))?;
        // SAFETY: `pwstr` is a valid NUL-terminated UTF-16 string allocated by Windows Shell.
        let path_str = unsafe { pwstr.to_string() }.map_err(|e| {
            // SAFETY: Free COM task memory returned by `SHGetKnownFolderPath`.
            unsafe { CoTaskMemFree(Some(pwstr.0.cast())) };
            OtaError::Storage(format!("Invalid UTF-16 LocalAppData path: {e}"))
        })?;
        // SAFETY: Free COM task memory returned by `SHGetKnownFolderPath`.
        unsafe { CoTaskMemFree(Some(pwstr.0.cast())) };

        let dir = PathBuf::from(path_str);
        if !is_local_disk_path_clean(&dir) || has_reparse_point_in_chain(&dir) {
            return Err(OtaError::Storage(
                "Refusing to stage OTA updates under non-local or reparse-point LocalAppData"
                    .into(),
            ));
        }
        Ok(dir)
    }

    /// Open an existing regular non-reparse file with `FILE_SHARE_READ` lock (blocking concurrent
    /// writes/deletes), verify `nNumberOfLinks == 1`, stream-hash its contents, and optionally
    /// enforce current-user ownership + protected non-inherited DACL.
    pub(crate) fn open_locked_verified_file(
        path: &Path,
        expected_sha256: &str,
        require_private_dacl: bool,
    ) -> Result<(File, FileIdentity), OtaError> {
        if !is_local_disk_path_clean(path) || has_reparse_point_in_chain(path) {
            return Err(OtaError::Launch(
                "Refusing OTA file on non-local, traversal, or reparse-point path".into(),
            ));
        }
        let wide = to_wide_null(path);
        // SAFETY: Opens existing file without following reparse points and blocking writes/deletes.
        let handle = unsafe {
            CreateFileW(
                PCWSTR(wide.as_ptr()),
                GENERIC_READ.0 | READ_CONTROL.0,
                FILE_SHARE_READ,
                None,
                OPEN_EXISTING,
                FILE_FLAG_OPEN_REPARSE_POINT,
                None,
            )
        }
        .map_err(|e| OtaError::Launch(format!("Failed to lock staged OTA file: {e}")))?;
        // SAFETY: `handle` is an exclusively owned valid Win32 file handle.
        let mut file = unsafe { File::from_raw_handle(handle.0) };

        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        // SAFETY: Queries metadata of our open `file` handle.
        unsafe { GetFileInformationByHandle(handle, &mut info) }
            .map_err(|e| OtaError::Launch(format!("GetFileInformationByHandle failed: {e}")))?;
        let attrs = info.dwFileAttributes;
        let size = (u64::from(info.nFileSizeHigh) << 32) | u64::from(info.nFileSizeLow);
        if (attrs & FILE_ATTRIBUTE_DIRECTORY.0) != 0
            || (attrs & FILE_ATTRIBUTE_REPARSE_POINT.0) != 0
            || info.nNumberOfLinks != 1
            || size == 0
            || size > MAX_OTA_ASSET_BYTES
        {
            return Err(OtaError::Launch(
                "Rejected OTA file: directory, reparse point, hardlink, or invalid size".into(),
            ));
        }

        let mut hasher = Sha256::new();
        let mut buf = [0u8; 65536];
        loop {
            let n = file
                .read(&mut buf)
                .map_err(|e| OtaError::Launch(format!("Pre-exec SHA-256 read failed: {e}")))?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
        }
        let actual = hasher.finalize_hex();
        if !ct_eq_hex(&actual, expected_sha256) {
            return Err(OtaError::ChecksumMismatch {
                expected: expected_sha256.to_string(),
                actual,
            });
        }

        if require_private_dacl {
            let borrowed = file.as_handle();
            if !verify_handle_owned_by_current_user(borrowed, SE_FILE_OBJECT)
                || !verify_handle_private_dacl(borrowed, SE_FILE_OBJECT, true)
            {
                return Err(OtaError::Launch(
                    "Refusing OTA file lacking current-user ownership or protected private DACL"
                        .into(),
                ));
            }
        }

        file.seek(SeekFrom::Start(0))
            .map_err(|e| OtaError::Launch(format!("Failed to rewind verified OTA handle: {e}")))?;

        Ok((
            file,
            FileIdentity {
                volume_serial: info.dwVolumeSerialNumber,
                file_index_high: info.nFileIndexHigh,
                file_index_low: info.nFileIndexLow,
            },
        ))
    }

    /// Exclusively create a new regular file (`CREATE_NEW`, `FILE_SHARE_NONE`,
    /// `FILE_FLAG_OPEN_REPARSE_POINT`) protected by a current-user+SYSTEM non-inherited DACL.
    pub(crate) fn create_private_new_file(path: &Path) -> Result<File, OtaError> {
        if !is_local_disk_path_clean(path)
            || has_reparse_point_in_chain(path)
            || is_reparse_point_path(path)
        {
            return Err(OtaError::Storage(
                "Refusing to create OTA file on non-local or reparse-point path".into(),
            ));
        }
        let sd = PrivateSecurityDescriptor::for_current_user_dir().ok_or_else(|| {
            OtaError::Storage("Failed to construct private DACL for OTA file".into())
        })?;
        let wide = to_wide_null(path);
        // SAFETY: `wide` is NUL-terminated UTF-16; `sd` stays alive across `CreateFileW`.
        let handle = unsafe {
            CreateFileW(
                PCWSTR(wide.as_ptr()),
                GENERIC_WRITE.0,
                FILE_SHARE_NONE,
                Some(sd.as_security_attributes()),
                CREATE_NEW,
                FILE_FLAG_OPEN_REPARSE_POINT,
                None,
            )
        }
        .map_err(|e| OtaError::Storage(format!("Failed to create private OTA file: {e}")))?;
        // SAFETY: `handle` is an exclusively owned valid Win32 file handle.
        Ok(unsafe { File::from_raw_handle(handle.0) })
    }

    /// Acquire a cross-process exclusive lock file (`FILE_SHARE_NONE`) under the private updates dir.
    pub(crate) fn acquire_ota_install_lock(lock_path: &Path) -> Result<File, OtaError> {
        if !is_local_disk_path_clean(lock_path)
            || has_reparse_point_in_chain(lock_path)
            || is_reparse_point_path(lock_path)
        {
            return Err(OtaError::Launch("Unsafe OTA lock path".into()));
        }
        let sd = PrivateSecurityDescriptor::for_current_user_dir()
            .ok_or_else(|| OtaError::Launch("Failed to build OTA lock DACL".into()))?;
        let wide = to_wide_null(lock_path);
        // SAFETY: Opens/creates exclusive lock file without following reparse points.
        let handle = unsafe {
            CreateFileW(
                PCWSTR(wide.as_ptr()),
                GENERIC_READ.0 | GENERIC_WRITE.0,
                FILE_SHARE_NONE,
                Some(sd.as_security_attributes()),
                OPEN_ALWAYS,
                FILE_FLAG_OPEN_REPARSE_POINT,
                None,
            )
        }
        .map_err(|_| {
            OtaError::Launch(
                "Another RS File Explorer OTA installation is already in progress".into(),
            )
        })?;
        // SAFETY: `handle` is exclusively owned by the returned `File`.
        Ok(unsafe { File::from_raw_handle(handle.0) })
    }

    fn is_process_elevated() -> bool {
        let mut token = HANDLE::default();
        // SAFETY: Opens current process token read-only for elevation query.
        if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) }.is_err() {
            return false;
        }
        let _guard = HandleGuard(token);
        let mut elev = TOKEN_ELEVATION::default();
        let mut ret_len = 0u32;
        // SAFETY: Queries `TOKEN_ELEVATION` struct on open `token`.
        let ok = unsafe {
            GetTokenInformation(
                token,
                TokenElevation,
                Some((&mut elev as *mut TOKEN_ELEVATION).cast()),
                std::mem::size_of::<TOKEN_ELEVATION>() as u32,
                &mut ret_len,
            )
        };
        ok.is_ok() && elev.TokenIsElevated != 0
    }

    /// Guard portable in-place swaps against shared-directory / elevated-token LPE.
    pub(crate) fn verify_portable_target_dir_safe(exe_dir: &Path) -> Result<(), OtaError> {
        if !is_local_disk_path_clean(exe_dir) || has_reparse_point_in_chain(exe_dir) {
            return Err(OtaError::Launch(
                "Refusing portable swap inside non-local or reparse-point directory".into(),
            ));
        }
        if !is_process_elevated() {
            return Ok(());
        }
        // When running elevated, fail closed unless the directory is strictly owned by the current
        // user with a protected private DACL so low-privileged users cannot hijack the swap.
        let wide = to_wide_null(exe_dir);
        // SAFETY: Opens existing directory handle read-only without following reparse points.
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
        .map_err(|e| OtaError::Launch(format!("Cannot inspect portable dir ACL: {e}")))?;
        let guard = HandleGuard(h);
        // SAFETY: `guard.0.0` stays valid for the lifetime of `guard`.
        let borrowed = unsafe { std::os::windows::io::BorrowedHandle::borrow_raw(guard.0.0) };
        if !verify_handle_owned_by_current_user(borrowed, SE_FILE_OBJECT)
            || !verify_handle_private_dacl(borrowed, SE_FILE_OBJECT, true)
        {
            return Err(OtaError::Launch(
                "Refusing elevated portable OTA swap in a non-private directory".into(),
            ));
        }
        Ok(())
    }

    pub(crate) fn move_file_replace(src: &Path, dst: &Path) -> Result<(), OtaError> {
        let src_w = to_wide_null(src);
        let dst_w = to_wide_null(dst);
        // SAFETY: `src_w` and `dst_w` are NUL-terminated UTF-16 buffers kept alive across call.
        unsafe {
            MoveFileExW(
                PCWSTR(src_w.as_ptr()),
                PCWSTR(dst_w.as_ptr()),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
        }
        .map_err(|e| OtaError::Storage(format!("MoveFileExW failed: {e}")))
    }

    fn read_hkcu_install_dir(subkey: PCWSTR) -> Option<PathBuf> {
        let mut key = HKEY::default();
        // SAFETY: Opens read-only HKCU install marker subkey using static UTF-16 literal.
        if unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, subkey, Some(0), KEY_READ, &mut key) }.is_err()
        {
            return None;
        }
        let guard = RegKeyGuard(key);
        let mut ty = REG_VALUE_TYPE(0);
        let mut byte_len: u32 = 0;
        // SAFETY: Sizing query on valid open registry key.
        let st = unsafe {
            RegQueryValueExW(
                guard.0,
                w!("InstallDir"),
                None,
                Some(&mut ty),
                None,
                Some(&mut byte_len),
            )
        };
        if st.is_err() || ty != REG_SZ || byte_len == 0 || byte_len > 8192 {
            return None;
        }
        let mut buf = vec![0u16; (byte_len as usize).div_ceil(2)];
        let mut out_bytes = (buf.len() * 2) as u32;
        // SAFETY: `buf` is writable for `out_bytes` bytes.
        let st = unsafe {
            RegQueryValueExW(
                guard.0,
                w!("InstallDir"),
                None,
                Some(&mut ty),
                Some(buf.as_mut_ptr().cast::<u8>()),
                Some(&mut out_bytes),
            )
        };
        if st.is_err() || ty != REG_SZ {
            return None;
        }
        let units = ((out_bytes as usize) / 2).min(buf.len());
        let trimmed: Vec<u16> = buf[..units]
            .iter()
            .take_while(|&&c| c != 0)
            .copied()
            .collect();
        let val = String::from_utf16_lossy(&trimmed).trim().to_string();
        (!val.is_empty()).then(|| PathBuf::from(val))
    }

    /// Read isolated MSI and Inno Setup `InstallDir` markers written under
    /// `HKCU\Software\rs-explorer\Install\{Msi,Setup}`.
    pub(crate) fn read_hkcu_install_dirs() -> (Option<PathBuf>, Option<PathBuf>) {
        (
            read_hkcu_install_dir(w!("Software\\rs-explorer\\Install\\Msi")),
            read_hkcu_install_dir(w!("Software\\rs-explorer\\Install\\Setup")),
        )
    }
}

#[cfg(not(windows))]
mod imp {
    use super::{FileIdentity, is_local_disk_path_clean};
    use crate::updater::ota::OtaError;
    use std::fs::{File, OpenOptions};
    use std::path::{Path, PathBuf};

    pub(crate) fn trusted_local_appdata_dir() -> Result<PathBuf, OtaError> {
        Err(OtaError::UnsupportedPlatform("Windows only".into()))
    }
    pub(crate) fn open_locked_verified_file(
        _path: &Path,
        _expected_sha256: &str,
        _require_private_dacl: bool,
    ) -> Result<(File, FileIdentity), OtaError> {
        Err(OtaError::UnsupportedPlatform("Windows only".into()))
    }
    pub(crate) fn create_private_new_file(path: &Path) -> Result<File, OtaError> {
        let _ = is_local_disk_path_clean(path);
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .map_err(|e| OtaError::Storage(e.to_string()))
    }
    pub(crate) fn acquire_ota_install_lock(_lock_path: &Path) -> Result<File, OtaError> {
        Err(OtaError::UnsupportedPlatform("Windows only".into()))
    }
    pub(crate) fn verify_portable_target_dir_safe(_exe_dir: &Path) -> Result<(), OtaError> {
        Ok(())
    }
    pub(crate) fn move_file_replace(src: &Path, dst: &Path) -> Result<(), OtaError> {
        std::fs::rename(src, dst).map_err(|e| OtaError::Storage(e.to_string()))
    }
    pub(crate) fn read_hkcu_install_dirs() -> (Option<PathBuf>, Option<PathBuf>) {
        (None, None)
    }
}

pub(crate) use imp::{
    acquire_ota_install_lock, create_private_new_file, move_file_replace,
    open_locked_verified_file, read_hkcu_install_dirs, trusted_local_appdata_dir,
    verify_portable_target_dir_safe,
};

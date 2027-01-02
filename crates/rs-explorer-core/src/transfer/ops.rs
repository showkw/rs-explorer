use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

use crate::i18n::current_strings;

use super::JobControl;
#[cfg(windows)]
use super::path_util::to_win32_wide;
pub(crate) use super::path_util::{
    TEMP_SEQ, is_link_or_junction, is_same_or_descendant, long_path, modified_unix_secs,
    normalize_compare_path, same_parent_dir, unique_copy_destination,
};

pub(crate) enum CopyError {
    Cancelled,
    Io(io::Error),
}

/// Temporarily clears `FILE_ATTRIBUTE_READONLY` on `path` and returns `Some(original_attrs)` if
/// cleared so the caller can restore it on publish failure.
#[cfg(windows)]
fn clear_readonly_temporarily(path: &Path) -> Option<u32> {
    use windows::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_READONLY, FILE_FLAGS_AND_ATTRIBUTES, GetFileAttributesW,
        INVALID_FILE_ATTRIBUTES, SetFileAttributesW,
    };
    use windows::core::PCWSTR;

    let wide = to_win32_wide(path);
    // SAFETY: `wide` is NUL-terminated UTF-16 valid across the Win32 attribute calls.
    let attrs = unsafe { GetFileAttributesW(PCWSTR(wide.as_ptr())) };
    if attrs != INVALID_FILE_ATTRIBUTES && (attrs & FILE_ATTRIBUTE_READONLY.0) != 0 {
        let cleared = FILE_FLAGS_AND_ATTRIBUTES(attrs & !FILE_ATTRIBUTE_READONLY.0);
        // SAFETY: Clears only the Windows READONLY attribute right before publish.
        if unsafe { SetFileAttributesW(PCWSTR(wide.as_ptr()), cleared) }.is_ok() {
            return Some(attrs);
        }
    }
    None
}

#[cfg(windows)]
fn restore_attributes(path: &Path, attrs: u32) {
    use windows::Win32::Storage::FileSystem::{FILE_FLAGS_AND_ATTRIBUTES, SetFileAttributesW};
    use windows::core::PCWSTR;

    let wide = to_win32_wide(path);
    // SAFETY: Restores original Win32 file attributes after a failed replace.
    let _ = unsafe { SetFileAttributesW(PCWSTR(wide.as_ptr()), FILE_FLAGS_AND_ATTRIBUTES(attrs)) };
}

fn remove_staging_file(path: &Path) {
    #[cfg(windows)]
    let _ = clear_readonly_temporarily(path);
    let _ = fs::remove_file(path);
}

/// Attempt an O(1) atomic same-volume move via `MoveFileExW` (without `MOVEFILE_COPY_ALLOWED`).
/// When `replace_file` is `true`, verifies that `dst` still matches `expected_dst` before clearing
/// read-only attributes or replacing so concurrently modified versions are never lost.
#[cfg(windows)]
pub(crate) fn try_atomic_same_volume_move(
    src: &Path,
    dst: &Path,
    replace_file: bool,
    expected_dst: Option<FileIdentity>,
) -> io::Result<bool> {
    use windows::Win32::Foundation::ERROR_NOT_SAME_DEVICE;
    use windows::Win32::Storage::FileSystem::{
        MOVE_FILE_FLAGS, MOVEFILE_REPLACE_EXISTING, MoveFileExW,
    };
    use windows::core::PCWSTR;

    let should_replace = if replace_file {
        verify_replace_target_unchanged(dst, expected_dst)?
    } else {
        false
    };
    let saved_ro = if should_replace {
        clear_readonly_temporarily(dst)
    } else {
        None
    };
    let src_w = to_win32_wide(src);
    let dst_w = to_win32_wide(dst);
    let flags = if should_replace {
        MOVEFILE_REPLACE_EXISTING
    } else {
        MOVE_FILE_FLAGS(0)
    };
    // SAFETY: `src_w` and `dst_w` are NUL-terminated UTF-16 buffers valid for the call.
    match unsafe { MoveFileExW(PCWSTR(src_w.as_ptr()), PCWSTR(dst_w.as_ptr()), flags) } {
        Ok(()) => Ok(true),
        Err(_) => {
            let err = io::Error::last_os_error();
            if let Some(orig) = saved_ro {
                restore_attributes(dst, orig);
            }
            if err.raw_os_error() == Some(ERROR_NOT_SAME_DEVICE.0 as i32) {
                Ok(false)
            } else {
                Err(err)
            }
        }
    }
}

#[cfg(not(windows))]
pub(crate) fn try_atomic_same_volume_move(
    src: &Path,
    dst: &Path,
    replace_file: bool,
    expected_dst: Option<FileIdentity>,
) -> io::Result<bool> {
    if replace_file {
        let _ = verify_replace_target_unchanged(dst, expected_dst)?;
    } else if fs::symlink_metadata(dst).is_ok() {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "destination already exists",
        ));
    }
    match fs::rename(src, dst) {
        Ok(()) => Ok(true),
        Err(e) if e.raw_os_error() == Some(18) => Ok(false),
        Err(e) => Err(e),
    }
}

#[cfg(windows)]
fn atomic_publish_staged_file(
    staged: &Path,
    dst: &Path,
    replace: bool,
    expected_dst: Option<FileIdentity>,
) -> io::Result<()> {
    use windows::Win32::Storage::FileSystem::{
        MOVE_FILE_FLAGS, MOVEFILE_REPLACE_EXISTING, MoveFileExW,
    };
    use windows::core::PCWSTR;

    let should_replace = if replace {
        verify_replace_target_unchanged(dst, expected_dst)?
    } else {
        false
    };
    let saved_ro = if should_replace {
        clear_readonly_temporarily(dst)
    } else {
        None
    };
    let src_w = to_win32_wide(staged);
    let dst_w = to_win32_wide(dst);
    let flags = if should_replace {
        MOVEFILE_REPLACE_EXISTING
    } else {
        MOVE_FILE_FLAGS(0)
    };
    // SAFETY: `src_w` and `dst_w` are NUL-terminated UTF-16 buffers valid for the call.
    if unsafe { MoveFileExW(PCWSTR(src_w.as_ptr()), PCWSTR(dst_w.as_ptr()), flags) }.is_err() {
        let err = io::Error::last_os_error();
        if let Some(orig) = saved_ro {
            restore_attributes(dst, orig);
        }
        return Err(err);
    }
    Ok(())
}

#[cfg(windows)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct FileIdentity {
    volume_serial: u32,
    index_high: u32,
    index_low: u32,
    size_high: u32,
    size_low: u32,
    write_high: u32,
    write_low: u32,
}

#[cfg(not(windows))]
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct FileIdentity {
    len: u64,
    modified: Option<std::time::SystemTime>,
}

/// Snapshot the on-disk identity & content version of `path` without following symlinks/junctions.
#[cfg(windows)]
pub(crate) fn query_path_identity(path: &Path) -> io::Result<FileIdentity> {
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE,
        FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    use windows::core::PCWSTR;

    let wide = to_win32_wide(path);
    // SAFETY: Opens existing path without following reparse points solely to query its identity.
    let handle = unsafe {
        CreateFileW(
            PCWSTR(wide.as_ptr()),
            FILE_READ_ATTRIBUTES.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_OPEN_REPARSE_POINT,
            None,
        )
    }
    .map_err(|_| io::Error::last_os_error())?;
    let guard = HandleGuard(handle);
    query_file_identity(guard.0)
}

#[cfg(not(windows))]
pub(crate) fn query_path_identity(path: &Path) -> io::Result<FileIdentity> {
    let meta = fs::symlink_metadata(path)?;
    Ok(FileIdentity {
        len: meta.len(),
        modified: meta.modified().ok(),
    })
}

/// Ensure a conflict-confirmed replacement target has not been modified or swapped by another
/// process since confirmation. Returns `Ok(true)` when it still matches `expected_dst`, `Ok(false)`
/// when the old target vanished (so caller should publish with fail-if-exists), or `Err` on change.
fn verify_replace_target_unchanged(
    dst: &Path,
    expected_dst: Option<FileIdentity>,
) -> io::Result<bool> {
    let Some(expected) = expected_dst else {
        return Err(io::Error::other(current_strings().xfer_err_dst_changed));
    };
    match query_path_identity(dst) {
        Ok(current) if current == expected => Ok(true),
        Ok(_) => Err(io::Error::other(current_strings().xfer_err_dst_changed)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

#[cfg(windows)]
struct HandleGuard(windows::Win32::Foundation::HANDLE);

#[cfg(windows)]
impl Drop for HandleGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: Valid Win32 handle opened by `CreateFileW`.
            let _ = unsafe { windows::Win32::Foundation::CloseHandle(self.0) };
        }
    }
}

#[cfg(windows)]
fn query_file_identity(handle: windows::Win32::Foundation::HANDLE) -> io::Result<FileIdentity> {
    use windows::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle,
    };
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: `handle` is valid and `info` is writable stack storage.
    unsafe { GetFileInformationByHandle(handle, &mut info) }
        .map_err(|_| io::Error::last_os_error())?;
    Ok(FileIdentity {
        volume_serial: info.dwVolumeSerialNumber,
        index_high: info.nFileIndexHigh,
        index_low: info.nFileIndexLow,
        size_high: info.nFileSizeHigh,
        size_low: info.nFileSizeLow,
        write_high: info.ftLastWriteTime.dwHighDateTime,
        write_low: info.ftLastWriteTime.dwLowDateTime,
    })
}

/// Lock the source file against concurrent writes/renames/deletions (`FILE_SHARE_READ` only) while
/// still permitting `CopyFileExW` to read it, returning the guard & verified identity snapshot.
#[cfg(windows)]
fn lock_source_for_move(src: &Path) -> io::Result<(HandleGuard, FileIdentity)> {
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES, FILE_SHARE_READ,
        OPEN_EXISTING,
    };
    use windows::core::PCWSTR;

    let wide = to_win32_wide(src);
    // SAFETY: Opens existing source file with metadata-read + read-only sharing (blocks concurrent writes/deletes).
    let handle = unsafe {
        CreateFileW(
            PCWSTR(wide.as_ptr()),
            FILE_READ_ATTRIBUTES.0,
            FILE_SHARE_READ,
            None,
            OPEN_EXISTING,
            FILE_FLAG_OPEN_REPARSE_POINT,
            None,
        )
    }
    .map_err(|_| io::Error::last_os_error())?;
    let guard = HandleGuard(handle);
    let id = query_file_identity(guard.0)?;
    Ok((guard, id))
}

/// Delete `src` strictly via the verified open handle: verifies NTFS file identity BEFORE touching
/// any attribute, clears `READONLY` on that exact handle only if needed, and restores `READONLY` on
/// that same handle if `FileDispositionInfo` fails.
#[cfg(windows)]
fn delete_verified_source_file(src: &Path, expected: FileIdentity) -> io::Result<()> {
    use std::ffi::c_void;
    use windows::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, CreateFileW, DELETE, FILE_ATTRIBUTE_READONLY, FILE_BASIC_INFO,
        FILE_DISPOSITION_INFO, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES,
        FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_WRITE_ATTRIBUTES, FileBasicInfo,
        FileDispositionInfo, GetFileInformationByHandle, OPEN_EXISTING, SetFileInformationByHandle,
    };
    use windows::core::PCWSTR;

    let wide = to_win32_wide(src);
    // SAFETY: Opens existing file without modifying any attributes prior to identity verification.
    let handle = unsafe {
        CreateFileW(
            PCWSTR(wide.as_ptr()),
            (DELETE | FILE_READ_ATTRIBUTES | FILE_WRITE_ATTRIBUTES).0,
            FILE_SHARE_READ | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_OPEN_REPARSE_POINT,
            None,
        )
    }
    .map_err(|_| io::Error::last_os_error())?;
    let guard = HandleGuard(handle);
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: `guard.0` is valid and `info` is writable stack storage.
    unsafe { GetFileInformationByHandle(guard.0, &mut info) }
        .map_err(|_| io::Error::last_os_error())?;
    let current = FileIdentity {
        volume_serial: info.dwVolumeSerialNumber,
        index_high: info.nFileIndexHigh,
        index_low: info.nFileIndexLow,
        size_high: info.nFileSizeHigh,
        size_low: info.nFileSizeLow,
        write_high: info.ftLastWriteTime.dwHighDateTime,
        write_low: info.ftLastWriteTime.dwLowDateTime,
    };
    if current != expected {
        return Err(io::Error::other(
            "source file changed during transfer; kept original source intact",
        ));
    }

    let orig_attrs = info.dwFileAttributes;
    let mut cleared_ro = false;
    if (orig_attrs & FILE_ATTRIBUTE_READONLY.0) != 0 {
        let basic = FILE_BASIC_INFO {
            FileAttributes: orig_attrs & !FILE_ATTRIBUTE_READONLY.0,
            ..Default::default()
        };
        // SAFETY: Clears READONLY strictly on the already-verified open handle.
        if unsafe {
            SetFileInformationByHandle(
                guard.0,
                FileBasicInfo,
                (&basic as *const FILE_BASIC_INFO).cast::<c_void>(),
                std::mem::size_of::<FILE_BASIC_INFO>() as u32,
            )
        }
        .is_ok()
        {
            cleared_ro = true;
        }
    }

    let disp = FILE_DISPOSITION_INFO { DeleteFile: true };
    // SAFETY: `guard.0` is an open verified handle with `DELETE` access.
    if unsafe {
        SetFileInformationByHandle(
            guard.0,
            FileDispositionInfo,
            (&disp as *const FILE_DISPOSITION_INFO).cast::<c_void>(),
            std::mem::size_of::<FILE_DISPOSITION_INFO>() as u32,
        )
    }
    .is_err()
    {
        let err = io::Error::last_os_error();
        if cleared_ro {
            let restore = FILE_BASIC_INFO {
                FileAttributes: orig_attrs,
                ..Default::default()
            };
            // SAFETY: Restores original READONLY attribute on the exact handle when delete fails.
            let _ = unsafe {
                SetFileInformationByHandle(
                    guard.0,
                    FileBasicInfo,
                    (&restore as *const FILE_BASIC_INFO).cast::<c_void>(),
                    std::mem::size_of::<FILE_BASIC_INFO>() as u32,
                )
            };
        }
        return Err(err);
    }
    Ok(())
}

/// Copy `src` to `dst` through an atomic sibling staging file using Win32 `CopyFileExW` so ALL
/// NTFS Alternate Data Streams (e.g. `Zone.Identifier`), file attributes, and timestamps are
/// faithfully preserved, with cooperative Pause/Resume, instant Cancel, and verified Move deletion.
#[cfg(windows)]
pub(crate) fn copy_or_move_file_native(
    src: &Path,
    dst: &Path,
    replace: bool,
    expected_dst: Option<FileIdentity>,
    delete_source_after: bool,
    ctrl: &JobControl,
    on_chunk: &mut dyn FnMut(u64),
) -> Result<(), CopyError> {
    use std::ffi::c_void;
    use windows::Win32::Foundation::{ERROR_REQUEST_ABORTED, HANDLE};
    use windows::Win32::Storage::FileSystem::{
        COPY_FILE_FAIL_IF_EXISTS, COPYPROGRESSROUTINE_PROGRESS, CopyFileExW,
        LPPROGRESS_ROUTINE_CALLBACK_REASON, PROGRESS_CANCEL, PROGRESS_CONTINUE,
    };
    use windows::core::{BOOL, PCWSTR};

    if ctrl.wait_if_paused_or_cancelled() {
        return Err(CopyError::Cancelled);
    }

    // In Move mode, freeze source writes/renames for the duration of the copy and record its identity.
    let move_lock = if delete_source_after {
        Some(lock_source_for_move(src).map_err(CopyError::Io)?)
    } else {
        None
    };

    let parent = dst.parent().unwrap_or_else(|| Path::new("."));
    let pid = std::process::id();
    let src_w = to_win32_wide(src);

    struct CbState<'a> {
        ctrl: &'a JobControl,
        on_chunk: &'a mut dyn FnMut(u64),
        last_bytes: u64,
    }

    unsafe extern "system" fn copy_progress_cb(
        _total_file_size: i64,
        total_bytes_transferred: i64,
        _stream_size: i64,
        _stream_bytes_transferred: i64,
        _dw_stream_number: u32,
        _dw_callback_reason: LPPROGRESS_ROUTINE_CALLBACK_REASON,
        _h_source_file: HANDLE,
        _h_destination_file: HANDLE,
        lp_data: *const c_void,
    ) -> COPYPROGRESSROUTINE_PROGRESS {
        if lp_data.is_null() {
            return PROGRESS_CONTINUE;
        }
        // SAFETY: `lp_data` points to `CbState` live on the calling stack throughout `CopyFileExW`.
        let st = unsafe { &mut *(lp_data as *mut CbState<'_>) };
        let cur = total_bytes_transferred.max(0) as u64;
        if cur > st.last_bytes {
            let delta = cur - st.last_bytes;
            st.last_bytes = cur;
            (st.on_chunk)(delta);
        }
        if st.ctrl.wait_if_paused_or_cancelled() {
            PROGRESS_CANCEL
        } else {
            PROGRESS_CONTINUE
        }
    }

    let mut staged_path = PathBuf::new();
    let mut copy_ok = false;
    let mut last_err: Option<CopyError> = None;

    for _ in 0..64 {
        let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        staged_path = parent.join(format!(".rsx-part-{pid}-{seq}.tmp"));
        let dst_w = to_win32_wide(&staged_path);
        let mut cb_state = CbState {
            ctrl,
            on_chunk,
            last_bytes: 0,
        };
        let mut cancel_flag = BOOL(0);
        // SAFETY: All pointers and UTF-16 buffers outlive the synchronous `CopyFileExW` call.
        let res = unsafe {
            CopyFileExW(
                PCWSTR(src_w.as_ptr()),
                PCWSTR(dst_w.as_ptr()),
                Some(copy_progress_cb),
                Some((&mut cb_state as *mut CbState<'_>).cast::<c_void>()),
                Some(&mut cancel_flag),
                COPY_FILE_FAIL_IF_EXISTS,
            )
        };
        match res {
            Ok(()) => {
                copy_ok = true;
                break;
            }
            Err(_) => {
                let err = io::Error::last_os_error();
                if err.kind() == io::ErrorKind::AlreadyExists {
                    continue;
                }
                remove_staging_file(&staged_path);
                if ctrl.is_cancelled() || err.raw_os_error() == Some(ERROR_REQUEST_ABORTED.0 as i32)
                {
                    last_err = Some(CopyError::Cancelled);
                } else {
                    last_err = Some(CopyError::Io(err));
                }
                break;
            }
        }
    }

    if !copy_ok {
        return Err(last_err.unwrap_or_else(|| {
            CopyError::Io(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "failed to allocate transfer staging file",
            ))
        }));
    }

    if ctrl.wait_if_paused_or_cancelled() {
        remove_staging_file(&staged_path);
        return Err(CopyError::Cancelled);
    }

    if let Err(e) = atomic_publish_staged_file(&staged_path, dst, replace, expected_dst) {
        remove_staging_file(&staged_path);
        return Err(CopyError::Io(e));
    }

    if let Some((lock_guard, expected_id)) = move_lock {
        // Re-verify before releasing lock, then perform identity-checked handle deletion.
        let still_same = query_file_identity(lock_guard.0).is_ok_and(|cur| cur == expected_id);
        drop(lock_guard);
        if !still_same {
            return Err(CopyError::Io(io::Error::other(
                "source file changed during transfer; kept original source intact",
            )));
        }
        delete_verified_source_file(src, expected_id).map_err(CopyError::Io)?;
    }

    Ok(())
}

#[cfg(not(windows))]
pub(crate) fn copy_or_move_file_native(
    src: &Path,
    dst: &Path,
    replace: bool,
    expected_dst: Option<FileIdentity>,
    delete_source_after: bool,
    ctrl: &JobControl,
    on_chunk: &mut dyn FnMut(u64),
) -> Result<(), CopyError> {
    if ctrl.wait_if_paused_or_cancelled() {
        return Err(CopyError::Cancelled);
    }
    if replace {
        verify_replace_target_unchanged(dst, expected_dst).map_err(CopyError::Io)?;
    } else if fs::symlink_metadata(dst).is_ok() {
        return Err(CopyError::Io(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "destination already exists",
        )));
    }
    let copied = fs::copy(src, dst).map_err(CopyError::Io)?;
    on_chunk(copied);
    if delete_source_after {
        fs::remove_file(src).map_err(CopyError::Io)?;
    }
    Ok(())
}

use std::collections::HashSet;
use std::fs;
use std::path::{Component, Path, PathBuf};

use rs_explorer_core::i18n::current_strings;
use rs_explorer_core::ipc::win_sec::has_reparse_point_in_chain;
use rs_explorer_core::transfer::{FileIdentity, query_path_identity};

use crate::ShellError;
use crate::ops::FileOpOutcome;

/// Confirmed file or directory moved into the Windows Recycle Bin, pairing its original path
/// with the exact `$R...` Recycle Bin path returned by `IFileOperationProgressSink::PostDeleteItem`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecycledItem {
    pub original_path: PathBuf,
    pub recycled_path: PathBuf,
    pub is_dir: bool,
}

/// Confirmed item restored from the Windows Recycle Bin (carries `FileIdentity` for safe `Ctrl+Y`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestoredRecycleItem {
    pub path: PathBuf,
    pub is_dir: bool,
    pub identity: Option<FileIdentity>,
}

/// Outcome of a Win32 delete operation including every item confirmed recycled into `$Recycle.Bin`.
#[derive(Debug, Clone)]
pub struct RecycleDeleteOutcome {
    pub outcome: FileOpOutcome,
    pub recycled: Vec<RecycledItem>,
}

/// Derive the matching `$I<rest>` Recycle Bin metadata file path from a verified local-disk
/// `<Drive>:\$Recycle.Bin\<CurrentUserSID>\$R<name>` path (Fail-Closed on Windows SID lookup,
/// rejects UNC prefixes, nested `$Recycle.Bin`, foreign SIDs, and NTFS ADS containing `:`,
/// while preserving raw UTF-16 filenames losslessly).
#[must_use]
pub fn sibling_recycle_metadata_path(recycled_path: &Path) -> Option<PathBuf> {
    #[cfg(windows)]
    let expected_sid = rs_explorer_core::ipc::win_sec::current_user_sid_string()?;
    #[cfg(windows)]
    return sibling_recycle_metadata_path_for_sid(recycled_path, Some(&expected_sid));
    #[cfg(not(windows))]
    sibling_recycle_metadata_path_for_sid(recycled_path, None)
}

/// Core validator parameterized by `expected_sid` so unit tests can assert exact SID binding.
#[must_use]
pub(crate) fn sibling_recycle_metadata_path_for_sid(
    recycled_path: &Path,
    expected_sid: Option<&str>,
) -> Option<PathBuf> {
    use std::path::Prefix;

    let comps: Vec<Component<'_>> = recycled_path.components().collect();
    if comps.len() != 5 {
        return None;
    }
    let Component::Prefix(prefix) = comps[0] else {
        return None;
    };
    if !matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)) {
        return None;
    }
    if !matches!(comps[1], Component::RootDir) {
        return None;
    }
    let Component::Normal(rb_os) = comps[2] else {
        return None;
    };
    if !rb_os
        .to_str()
        .is_some_and(|s| s.eq_ignore_ascii_case("$recycle.bin"))
    {
        return None;
    }
    let Component::Normal(sid_os) = comps[3] else {
        return None;
    };
    let sid_str = sid_os.to_str()?;
    if !sid_str.starts_with("S-1-") || sid_str.contains(':') {
        return None;
    }
    if let Some(req_sid) = expected_sid
        && !sid_str.eq_ignore_ascii_case(req_sid)
    {
        return None;
    }
    let Component::Normal(name_os) = comps[4] else {
        return None;
    };
    let meta_os = derive_meta_i_filename(name_os)?;
    let parent = recycled_path.parent()?;
    Some(parent.join(meta_os))
}

#[cfg(windows)]
fn derive_meta_i_filename(name_os: &std::ffi::OsStr) -> Option<std::ffi::OsString> {
    use std::os::windows::ffi::{OsStrExt, OsStringExt};

    let units: Vec<u16> = name_os.encode_wide().collect();
    if units.len() < 3
        || units[0] != u16::from(b'$')
        || (units[1] != u16::from(b'R') && units[1] != u16::from(b'r'))
        || units.contains(&u16::from(b':'))
    {
        return None;
    }
    let mut meta = Vec::with_capacity(units.len());
    meta.push(u16::from(b'$'));
    meta.push(u16::from(b'I'));
    meta.extend_from_slice(&units[2..]);
    Some(std::ffi::OsString::from_wide(&meta))
}

#[cfg(not(windows))]
fn derive_meta_i_filename(name_os: &std::ffi::OsStr) -> Option<std::ffi::OsString> {
    let name = name_os.to_str()?;
    let bytes = name.as_bytes();
    if bytes.len() < 3
        || bytes[0] != b'$'
        || !bytes[1].eq_ignore_ascii_case(&b'r')
        || name.contains(':')
    {
        return None;
    }
    Some(std::ffi::OsString::from(format!("$I{}", &name[2..])))
}

/// Move `paths` into the Windows Recycle Bin (or permanently delete when `permanent == true`)
/// using modern Win32 COM `IFileOperation` + `IFileOperationProgressSink`, capturing the exact
/// `$R...` Recycle Bin locations for zero-guesswork `Ctrl+Z` restore.
#[cfg(windows)]
pub fn delete_paths_capturing_recycled(
    hwnd_raw: isize,
    paths: &[PathBuf],
    permanent: bool,
    interactive: bool,
) -> Result<RecycleDeleteOutcome, ShellError> {
    use std::ffi::c_void;
    use std::sync::{Arc, Mutex};
    use windows::Win32::Foundation::{HWND, S_FALSE, S_OK};
    use windows::Win32::System::Com::{
        CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
    };
    use windows::Win32::UI::Shell::{
        FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FOF_WANTNUKEWARNING,
        FOFX_ADDUNDORECORD, FOFX_EARLYFAILURE, FOFX_RECYCLEONDELETE, FileOperation, IFileOperation,
        IFileOperationProgressSink, IShellItem, SHCreateItemFromParsingName,
    };
    use windows::core::PCWSTR;

    use crate::worker::recycle_sink::RecycleSink;

    if paths.is_empty() {
        return Ok(RecycleDeleteOutcome {
            outcome: FileOpOutcome::Completed(0),
            recycled: Vec::new(),
        });
    }

    struct ScopedCom(bool);
    impl Drop for ScopedCom {
        fn drop(&mut self) {
            if self.0 {
                // SAFETY: Matches a successful `CoInitializeEx` on this thread.
                unsafe { CoUninitialize() };
            }
        }
    }
    // SAFETY: Initializes STA COM if the caller thread has not initialized it yet.
    let com_hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let _com_guard = ScopedCom(com_hr == S_OK || com_hr == S_FALSE);

    struct AdviseGuard<'a> {
        op: &'a IFileOperation,
        cookie: u32,
    }
    impl Drop for AdviseGuard<'_> {
        fn drop(&mut self) {
            // SAFETY: Balances `IFileOperation::Advise` with the exact returned cookie.
            let _ = unsafe { self.op.Unadvise(self.cookie) };
        }
    }

    // SAFETY: Creates standard Windows Shell `FileOperation` COM object on initialized thread.
    let op: IFileOperation = unsafe { CoCreateInstance(&FileOperation, None, CLSCTX_ALL) }
        .map_err(|e| ShellError::Windows(format!("创建 IFileOperation 失败: {e}")))?;

    if hwnd_raw != 0 {
        // SAFETY: `hwnd_raw` is the active Win32 window handle owned by the app.
        let _ = unsafe { op.SetOwnerWindow(HWND(hwnd_raw as *mut c_void)) };
    }

    let flags = if permanent {
        if interactive {
            FOF_WANTNUKEWARNING
        } else {
            FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI | FOFX_EARLYFAILURE
        }
    } else if interactive {
        FOFX_ADDUNDORECORD | FOFX_RECYCLEONDELETE | FOF_ALLOWUNDO | FOF_NOCONFIRMATION
    } else {
        FOFX_ADDUNDORECORD
            | FOFX_RECYCLEONDELETE
            | FOF_ALLOWUNDO
            | FOF_NOCONFIRMATION
            | FOF_SILENT
            | FOF_NOERRORUI
            | FOFX_EARLYFAILURE
    };

    // SAFETY: Sets valid `FILEOPERATION_FLAGS` on the COM `IFileOperation` object.
    unsafe { op.SetOperationFlags(flags) }
        .map_err(|e| ShellError::Windows(format!("设置删除选项失败: {e}")))?;

    let recycled_buf = Arc::new(Mutex::new(Vec::<RecycledItem>::new()));
    let sink: IFileOperationProgressSink = RecycleSink {
        capture: !permanent,
        recycled: Arc::clone(&recycled_buf),
    }
    .into();
    // SAFETY: Registers progress sink and balances with `AdviseGuard::drop`.
    let cookie = unsafe { op.Advise(&sink) }
        .map_err(|e| ShellError::Windows(format!("注册删除进度回调失败: {e}")))?;
    let _advise_guard = AdviseGuard { op: &op, cookie };

    for path in paths {
        let wide = encode_shell_path_utf16(path);
        // SAFETY: `wide` is NUL-terminated UTF-16 valid across `SHCreateItemFromParsingName`.
        let item: IShellItem = unsafe { SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None) }
            .map_err(|e| {
                ShellError::Windows(format!("无法解析待删除路径 '{}': {e}", path.display()))
            })?;
        // SAFETY: Queues valid `IShellItem` for deletion on `IFileOperation`.
        unsafe { op.DeleteItem(&item, None) }
            .map_err(|e| ShellError::Windows(format!("加入删除队列失败: {e}")))?;
    }

    // SAFETY: Executes queued delete operations synchronously on the STA worker thread.
    let perform_res = unsafe { op.PerformOperations() };
    // SAFETY: Queries whether the user cancelled any queued operation.
    let aborted = unsafe { op.GetAnyOperationsAborted() }.is_ok_and(|b| b.as_bool());
    let recycled = recycled_buf
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();

    if aborted {
        return Ok(RecycleDeleteOutcome {
            outcome: FileOpOutcome::Aborted,
            recycled,
        });
    }
    perform_res.map_err(|e| ShellError::Windows(format!("删除操作失败: {e}")))?;
    Ok(RecycleDeleteOutcome {
        outcome: FileOpOutcome::Completed(paths.len()),
        recycled,
    })
}

#[cfg(not(windows))]
pub fn delete_paths_capturing_recycled(
    _hwnd_raw: isize,
    paths: &[PathBuf],
    _permanent: bool,
    _interactive: bool,
) -> Result<RecycleDeleteOutcome, ShellError> {
    for p in paths {
        if p.is_dir() {
            fs::remove_dir_all(p)?;
        } else {
            fs::remove_file(p)?;
        }
    }
    Ok(RecycleDeleteOutcome {
        outcome: FileOpOutcome::Completed(paths.len()),
        recycled: Vec::new(),
    })
}

/// Atomically restore previously recycled items from `$Recycle.Bin` back to their exact original
/// paths using non-replacing `MoveFileExW(0)` (zero TOCTOU overwrite risk), verifying ancestor
/// reparse-point safety, cleaning up sibling `$I...` metadata, and capturing restored object
/// identities for both files and directories.
pub fn restore_recycled_items(
    items: &[RecycledItem],
) -> (Vec<RestoredRecycleItem>, Vec<RecycledItem>, Option<String>) {
    let s = current_strings();
    let mut restored = Vec::new();
    let mut remaining = Vec::new();
    let mut first_error: Option<String> = None;
    let mut notify_dirs: Vec<PathBuf> = Vec::new();

    for item in items {
        let Some(meta_i_path) = sibling_recycle_metadata_path(&item.recycled_path) else {
            remaining.push(item.clone());
            first_error.get_or_insert_with(|| s.msg_recycle_invalid_path.to_string());
            continue;
        };
        let Some(rb_parent) = item.recycled_path.parent() else {
            remaining.push(item.clone());
            first_error.get_or_insert_with(|| s.msg_recycle_invalid_path.to_string());
            continue;
        };
        if has_reparse_point_in_chain(rb_parent) {
            remaining.push(item.clone());
            first_error.get_or_insert_with(|| s.msg_recycle_invalid_path.to_string());
            continue;
        }
        let Ok(src_meta) = fs::symlink_metadata(&item.recycled_path) else {
            remaining.push(item.clone());
            first_error.get_or_insert_with(|| s.msg_recycle_missing.to_string());
            continue;
        };
        if src_meta.file_type().is_symlink() {
            remaining.push(item.clone());
            first_error.get_or_insert_with(|| s.msg_recycle_invalid_path.to_string());
            continue;
        }
        let Some(orig_parent) = item.original_path.parent() else {
            remaining.push(item.clone());
            continue;
        };
        if !orig_parent.is_dir() || has_reparse_point_in_chain(orig_parent) {
            remaining.push(item.clone());
            first_error.get_or_insert_with(|| s.msg_recycle_parent_missing.to_string());
            continue;
        }
        if fs::symlink_metadata(&item.original_path).is_ok() {
            remaining.push(item.clone());
            first_error.get_or_insert_with(|| s.msg_recycle_conflict.to_string());
            continue;
        }

        if let Err(err) = move_no_replace(&item.recycled_path, &item.original_path) {
            remaining.push(item.clone());
            first_error.get_or_insert(err);
            continue;
        }

        // Remove companion `$I...` metadata only if it is a regular file (never a symlink);
        // distinguish `NotFound` from real inspection/deletion failures while keeping the restored item.
        match fs::symlink_metadata(&meta_i_path) {
            Ok(m) if !m.file_type().is_symlink() && m.is_file() => {
                if let Err(err) = fs::remove_file(&meta_i_path) {
                    log::warn!(
                        "Failed to remove Recycle Bin metadata '{}': {err}",
                        meta_i_path.display()
                    );
                    first_error
                        .get_or_insert_with(|| s.msg_recycle_meta_cleanup_failed.to_string());
                }
            }
            Ok(_) => {}
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => {
                log::warn!(
                    "Failed to inspect Recycle Bin metadata '{}': {err}",
                    meta_i_path.display()
                );
                first_error.get_or_insert_with(|| s.msg_recycle_meta_cleanup_failed.to_string());
            }
        }

        if !notify_dirs.iter().any(|d| d == rb_parent) {
            notify_dirs.push(rb_parent.to_path_buf());
        }
        if !notify_dirs.iter().any(|d| d == orig_parent) {
            notify_dirs.push(orig_parent.to_path_buf());
        }

        let identity = query_path_identity(&item.original_path).ok();
        restored.push(RestoredRecycleItem {
            path: item.original_path.clone(),
            is_dir: item.is_dir,
            identity,
        });
    }

    for dir in &notify_dirs {
        notify_shell_dir_updated(dir);
    }

    (restored, remaining, first_error)
}

/// Re-recycle previously restored items during `Ctrl+Y` redo after verifying BOTH ancestor
/// reparse-point safety and object `FileIdentity` (for files AND directories).
pub fn redo_recycle_items(
    hwnd_raw: isize,
    items: &[RestoredRecycleItem],
) -> (Vec<RecycledItem>, Vec<RestoredRecycleItem>, Option<String>) {
    let s = current_strings();
    let mut verified_items = Vec::new();
    let mut verified_paths = Vec::new();
    let mut skipped = Vec::new();

    for item in items {
        let Some(parent) = item.path.parent() else {
            skipped.push(item.clone());
            continue;
        };
        if has_reparse_point_in_chain(parent) {
            skipped.push(item.clone());
            continue;
        }
        let Ok(meta) = fs::symlink_metadata(&item.path) else {
            skipped.push(item.clone());
            continue;
        };
        if meta.file_type().is_symlink() || meta.is_dir() != item.is_dir {
            skipped.push(item.clone());
            continue;
        }
        let Some(expected) = item.identity else {
            skipped.push(item.clone());
            continue;
        };
        let Ok(actual) = query_path_identity(&item.path) else {
            skipped.push(item.clone());
            continue;
        };
        let identity_ok = if item.is_dir {
            actual.same_object(&expected)
        } else {
            actual == expected
        };
        if !identity_ok {
            skipped.push(item.clone());
            continue;
        }
        verified_paths.push(item.path.clone());
        verified_items.push(item.clone());
    }

    if verified_paths.is_empty() {
        return (
            Vec::new(),
            skipped,
            Some(s.msg_recycle_redo_modified.to_string()),
        );
    }

    match delete_paths_capturing_recycled(hwnd_raw, &verified_paths, false, true) {
        Ok(res) => {
            let recycled_set: HashSet<&Path> = res
                .recycled
                .iter()
                .map(|r| r.original_path.as_path())
                .collect();
            let mut remaining = skipped;
            for it in verified_items {
                if !recycled_set.contains(it.path.as_path()) {
                    remaining.push(it);
                }
            }
            match res.outcome {
                FileOpOutcome::Completed(_) => {
                    let partial_err =
                        (!remaining.is_empty()).then(|| s.msg_recycle_redo_modified.to_string());
                    (res.recycled, remaining, partial_err)
                }
                FileOpOutcome::Aborted => (
                    res.recycled,
                    remaining,
                    Some(s.msg_delete_cancelled.to_string()),
                ),
            }
        }
        Err(e) => (Vec::new(), items.to_vec(), Some(e.to_string())),
    }
}

#[cfg(windows)]
fn encode_shell_path_utf16(path: &Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    const EXT_PREFIX: [u16; 4] = [b'\\' as u16, b'\\' as u16, b'?' as u16, b'\\' as u16];
    const UNC_TAG: [u16; 4] = [b'U' as u16, b'N' as u16, b'C' as u16, b'\\' as u16];

    let wide: Vec<u16> = path.as_os_str().encode_wide().collect();
    let stripped = if let Some(rest) = wide.strip_prefix(&EXT_PREFIX)
        && rest.len() < 248
        && !rest.starts_with(&UNC_TAG)
    {
        rest
    } else {
        &wide
    };
    let mut out = Vec::with_capacity(stripped.len() + 1);
    out.extend_from_slice(stripped);
    out.push(0);
    out
}

#[cfg(windows)]
fn move_no_replace(src: &Path, dst: &Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Storage::FileSystem::{MOVE_FILE_FLAGS, MoveFileExW};
    use windows::core::PCWSTR;

    let src_w: Vec<u16> = src.as_os_str().encode_wide().chain(Some(0)).collect();
    let dst_w: Vec<u16> = dst.as_os_str().encode_wide().chain(Some(0)).collect();
    // SAFETY: Both buffers are valid NUL-terminated UTF-16; flags=0 atomically forbids overwriting.
    unsafe {
        MoveFileExW(
            PCWSTR(src_w.as_ptr()),
            PCWSTR(dst_w.as_ptr()),
            MOVE_FILE_FLAGS(0),
        )
    }
    .map_err(|e| {
        format!(
            "{}: {} ({e})",
            current_strings().msg_recycle_restore_failed,
            dst.display()
        )
    })
}

#[cfg(not(windows))]
fn move_no_replace(src: &Path, dst: &Path) -> Result<(), String> {
    fs::rename(src, dst).map_err(|e| e.to_string())
}

#[cfg(windows)]
fn notify_shell_dir_updated(dir: &Path) {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::UI::Shell::{SHCNE_UPDATEDIR, SHCNF_PATHW, SHChangeNotify};

    let wide: Vec<u16> = dir.as_os_str().encode_wide().chain(Some(0)).collect();
    // SAFETY: `wide` is a valid NUL-terminated UTF-16 path string matching `SHCNF_PATHW`.
    unsafe {
        SHChangeNotify(
            SHCNE_UPDATEDIR,
            SHCNF_PATHW,
            Some(wide.as_ptr().cast()),
            None,
        );
    }
}

#[cfg(not(windows))]
fn notify_shell_dir_updated(_dir: &Path) {}

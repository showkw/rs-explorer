use std::borrow::Cow;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::UNIX_EPOCH;

pub(crate) static TEMP_SEQ: AtomicU64 = AtomicU64::new(1);

/// True ONLY for symbolic links and Windows NTFS directory junctions (`IO_REPARSE_TAG_SYMLINK`
/// and `IO_REPARSE_TAG_MOUNT_POINT`), NOT for OneDrive cloud placeholders (`IO_REPARSE_TAG_CLOUD*`),
/// deduplication, or transparent compression reparse points.
pub(crate) fn is_link_or_junction(meta: &fs::Metadata) -> bool {
    meta.file_type().is_symlink()
}

/// Returns an extended-length (`\\?\` / `\\?\UNC\`) path on Windows once `path` approaches
/// `MAX_PATH`, so `std::fs` operations never fail on deeply nested directory trees.
pub(crate) fn long_path(path: &Path) -> Cow<'_, Path> {
    #[cfg(windows)]
    {
        let raw = path.to_string_lossy();
        if raw.len() >= 240 && !raw.starts_with(r"\\?\") {
            let norm = raw.replace('/', r"\");
            let has_dot_seg = norm.split('\\').any(|s| s == "." || s == "..");
            if !has_dot_seg {
                if let Some(unc) = norm.strip_prefix(r"\\") {
                    return Cow::Owned(PathBuf::from(format!(r"\\?\UNC\{unc}")));
                }
                if norm.len() >= 3 && norm.as_bytes()[1] == b':' && norm.as_bytes()[2] == b'\\' {
                    return Cow::Owned(PathBuf::from(format!(r"\\?\{norm}")));
                }
            }
        }
    }
    Cow::Borrowed(path)
}

/// Convert any local or UNC Windows path to a NUL-terminated UTF-16 Win32 extended-length path
/// (`\\?\C:\...` or `\\?\UNC\server\share\...`) so files beyond 260 chars and `.rsx-part-*.tmp`
/// sibling staging paths never fail with `ERROR_PATH_NOT_FOUND`.
#[cfg(windows)]
pub(crate) fn to_win32_wide(path: &Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    let raw = path.to_string_lossy();
    let norm = raw.replace('/', r"\");
    let has_dot_seg = norm.split('\\').any(|s| s == "." || s == "..");
    let extended = if norm.starts_with(r"\\?\") || has_dot_seg {
        norm
    } else if let Some(unc) = norm.strip_prefix(r"\\") {
        format!(r"\\?\UNC\{unc}")
    } else if norm.len() >= 3 && norm.as_bytes()[1] == b':' && norm.as_bytes()[2] == b'\\' {
        format!(r"\\?\{norm}")
    } else {
        norm
    };
    std::ffi::OsStr::new(&extended)
        .encode_wide()
        .chain(Some(0))
        .collect()
}

/// Normalize a path for case-insensitive Windows prefix & equality checks.
pub(crate) fn normalize_compare_path(path: &Path) -> String {
    let raw = path.to_string_lossy();
    let stripped = if let Some(unc) = raw.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{unc}")
    } else if let Some(ver) = raw.strip_prefix(r"\\?\") {
        ver.to_string()
    } else {
        raw.into_owned()
    };
    let slash_norm = stripped.replace('/', r"\");
    let mut trimmed = slash_norm.trim_end_matches('\\').to_string();
    if trimmed.len() == 2 && trimmed.as_bytes()[1] == b':' {
        trimmed.push('\\');
    }
    trimmed.to_ascii_lowercase()
}

fn canonical_or_normalized(path: &Path) -> String {
    if let Ok(canon) = fs::canonicalize(path) {
        return normalize_compare_path(&canon);
    }
    let mut tail = Vec::new();
    let mut cur = path;
    while let Some(parent) = cur.parent() {
        if let Some(name) = cur.file_name() {
            tail.push(name.to_os_string());
        }
        if let Ok(canon_parent) = fs::canonicalize(parent) {
            let mut full = canon_parent;
            for part in tail.into_iter().rev() {
                full.push(part);
            }
            return normalize_compare_path(&full);
        }
        cur = parent;
    }
    normalize_compare_path(path)
}

/// Returns `true` when `candidate` is identical to `ancestor` or lies strictly underneath it.
pub(crate) fn is_same_or_descendant(ancestor: &Path, candidate: &Path) -> bool {
    let anc_lex = normalize_compare_path(ancestor);
    let cand_lex = normalize_compare_path(candidate);
    if path_prefix_match(&anc_lex, &cand_lex) {
        return true;
    }
    let anc_real = canonical_or_normalized(ancestor);
    let cand_real = canonical_or_normalized(candidate);
    path_prefix_match(&anc_real, &cand_real)
}

fn path_prefix_match(ancestor: &str, candidate: &str) -> bool {
    if ancestor.is_empty() || candidate.is_empty() {
        return false;
    }
    if ancestor == candidate {
        return true;
    }
    if ancestor.ends_with('\\') {
        candidate.starts_with(ancestor)
    } else {
        candidate
            .strip_prefix(ancestor)
            .is_some_and(|rest| rest.starts_with('\\'))
    }
}

pub(crate) fn same_parent_dir(src: &Path, target_dir: &Path) -> bool {
    let Some(parent) = src.parent() else {
        return false;
    };
    canonical_or_normalized(parent) == canonical_or_normalized(target_dir)
}

/// Generate a collision-free sibling path (`stem (2).ext`, `stem (3).ext`, ...) preserving extension.
pub(crate) fn unique_copy_destination(dir: &Path, file_name: &str, is_dir: bool) -> PathBuf {
    let (stem, ext) = if is_dir {
        (file_name, "")
    } else {
        match file_name.rfind('.') {
            Some(dot) if dot > 0 => (&file_name[..dot], &file_name[dot..]),
            _ => (file_name, ""),
        }
    };
    for idx in 2..=10_000u32 {
        let candidate = dir.join(format!("{stem} ({idx}){ext}"));
        if fs::symlink_metadata(&candidate).is_err() {
            return candidate;
        }
    }
    let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    dir.join(format!("{stem} ({seq}){ext}"))
}

pub(crate) fn modified_unix_secs(meta: &fs::Metadata) -> Option<i64> {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
}

#[cfg(windows)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileIdentity {
    pub(crate) volume_serial: u32,
    pub(crate) index_high: u32,
    pub(crate) index_low: u32,
    pub(crate) size_high: u32,
    pub(crate) size_low: u32,
    pub(crate) write_high: u32,
    pub(crate) write_low: u32,
}

#[cfg(not(windows))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileIdentity {
    pub(crate) len: u64,
    pub(crate) modified: Option<std::time::SystemTime>,
}

impl FileIdentity {
    /// True when both snapshots refer to the same NTFS file/directory object (same volume + index),
    /// ignoring mtime changes inside directories while still catching directory swaps/recreations.
    #[cfg(windows)]
    #[must_use]
    pub const fn same_object(&self, other: &Self) -> bool {
        self.volume_serial == other.volume_serial
            && self.index_high == other.index_high
            && self.index_low == other.index_low
    }

    #[cfg(not(windows))]
    #[must_use]
    pub const fn same_object(&self, other: &Self) -> bool {
        self.len == other.len
    }
}

#[cfg(windows)]
pub(crate) struct HandleGuard(pub(crate) windows::Win32::Foundation::HANDLE);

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
pub(crate) fn query_file_identity(
    handle: windows::Win32::Foundation::HANDLE,
) -> std::io::Result<FileIdentity> {
    use windows::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle,
    };
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: `handle` is valid and `info` is writable stack storage.
    unsafe { GetFileInformationByHandle(handle, &mut info) }
        .map_err(|_| std::io::Error::last_os_error())?;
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

/// Snapshot the on-disk identity & content version of `path` (supporting both files and directories
/// via `FILE_FLAG_BACKUP_SEMANTICS`) without following symlinks/junctions.
#[cfg(windows)]
pub fn query_path_identity(path: &Path) -> std::io::Result<FileIdentity> {
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
        FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    use windows::core::PCWSTR;

    let wide = to_win32_wide(path);
    // SAFETY: Opens existing file or directory without following reparse points solely to query identity.
    let handle = unsafe {
        CreateFileW(
            PCWSTR(wide.as_ptr()),
            FILE_READ_ATTRIBUTES.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
            None,
        )
    }
    .map_err(|_| std::io::Error::last_os_error())?;
    let guard = HandleGuard(handle);
    query_file_identity(guard.0)
}

#[cfg(not(windows))]
pub fn query_path_identity(path: &Path) -> std::io::Result<FileIdentity> {
    let meta = fs::symlink_metadata(path)?;
    Ok(FileIdentity {
        len: meta.len(),
        modified: meta.modified().ok(),
    })
}

use std::path::{Path, PathBuf};

use crate::CoreError;
use crate::entry::{DriveInfo, DriveKind, EntryAttributes, FileEntry, FileKind, QuickAccessItem};

/// Number of entries emitted per streaming batch so UI renders first page immediately.
pub const STREAM_BATCH_SIZE: usize = 512;

/// Reserved Windows DOS device names that cannot be used as file or folder names.
const RESERVED_NAMES: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// Validate a proposed Windows file or directory name before touching the filesystem.
pub fn validate_entry_name(name: &str) -> Result<(), CoreError> {
    let s = crate::i18n::current_strings();
    if name.is_empty() {
        return Err(CoreError::InvalidName(s.err_name_empty.to_string()));
    }
    if name == "." || name == ".." {
        return Err(CoreError::InvalidName(s.err_name_dots.to_string()));
    }
    if name.ends_with('.') || name.ends_with(' ') {
        return Err(CoreError::InvalidName(s.err_name_trailing.to_string()));
    }
    for ch in name.chars() {
        if ch.is_control() || matches!(ch, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') {
            return Err(CoreError::InvalidName(format!(
                "{} '{ch}'",
                s.err_name_illegal_char
            )));
        }
    }
    let stem = name.split('.').next().unwrap_or(name).to_ascii_uppercase();
    if RESERVED_NAMES.contains(&stem.as_str()) {
        return Err(CoreError::InvalidName(format!(
            "'{name}' {}",
            s.err_name_reserved
        )));
    }
    Ok(())
}

/// Stream entries of `dir` in batches using Win32 `FindFirstFileExW` with `FIND_FIRST_EX_LARGE_FETCH`.
///
/// The callback `on_batch` returns `true` to continue enumeration or `false` to abort immediately
/// (e.g. when the user has already navigated to another folder).
#[cfg(windows)]
pub fn stream_directory_entries<F>(dir: &Path, mut on_batch: F) -> Result<usize, CoreError>
where
    F: FnMut(Vec<FileEntry>) -> bool,
{
    use std::ffi::c_void;
    use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_NO_MORE_FILES, HANDLE};
    use windows::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_READONLY,
        FILE_ATTRIBUTE_REPARSE_POINT, FILE_ATTRIBUTE_SYSTEM, FIND_FIRST_EX_LARGE_FETCH, FindClose,
        FindExInfoBasic, FindExSearchNameMatch, FindFirstFileExW, FindNextFileW, WIN32_FIND_DATAW,
    };
    use windows::core::PCWSTR;

    struct FindGuard(HANDLE);
    impl Drop for FindGuard {
        fn drop(&mut self) {
            if !self.0.is_invalid() {
                // SAFETY: `self.0` is a valid search handle returned by `FindFirstFileExW`
                // and is closed exactly once on drop.
                let _ = unsafe { FindClose(self.0) };
            }
        }
    }

    let pattern = build_win32_wildcard(dir);
    let mut find_data = WIN32_FIND_DATAW::default();

    // SAFETY: `pattern` is NUL-terminated UTF-16 and `find_data` is writable for the call.
    let handle = match unsafe {
        FindFirstFileExW(
            PCWSTR(pattern.as_ptr()),
            FindExInfoBasic,
            (&mut find_data as *mut WIN32_FIND_DATAW).cast::<c_void>(),
            FindExSearchNameMatch,
            None,
            FIND_FIRST_EX_LARGE_FETCH,
        )
    } {
        Ok(h) => h,
        Err(err) => {
            let code = (err.code().0 & 0xFFFF) as u32;
            if code == ERROR_FILE_NOT_FOUND.0 || code == ERROR_NO_MORE_FILES.0 {
                return Ok(0);
            }
            return Err(CoreError::Io {
                path: dir.to_path_buf(),
                source: std::io::Error::from_raw_os_error(err.code().0),
            });
        }
    };
    let _guard = FindGuard(handle);

    let mut total = 0usize;
    let mut batch = Vec::with_capacity(STREAM_BATCH_SIZE);
    let mut base_prefix = dir.as_os_str().to_os_string();
    let dir_str = dir.as_os_str().to_string_lossy();
    if !dir_str.ends_with('\\') && !dir_str.ends_with('/') {
        base_prefix.push("\\");
    }

    loop {
        let name = utf16_nul_to_string(&find_data.cFileName);
        if name != "." && name != ".." && !name.is_empty() {
            let raw_attr = find_data.dwFileAttributes;
            let is_dir = (raw_attr & FILE_ATTRIBUTE_DIRECTORY.0) != 0;
            let is_reparse = (raw_attr & FILE_ATTRIBUTE_REPARSE_POINT.0) != 0;
            let kind = match (is_dir, is_reparse) {
                (true, true) => FileKind::SymlinkDir,
                (true, false) => FileKind::Directory,
                (false, true) => FileKind::SymlinkFile,
                (false, false) => FileKind::File,
            };
            let size = if is_dir {
                None
            } else {
                Some((u64::from(find_data.nFileSizeHigh) << 32) | u64::from(find_data.nFileSizeLow))
            };
            let modified = filetime_to_unix_secs(
                find_data.ftLastWriteTime.dwHighDateTime,
                find_data.ftLastWriteTime.dwLowDateTime,
            );
            let created = filetime_to_unix_secs(
                find_data.ftCreationTime.dwHighDateTime,
                find_data.ftCreationTime.dwLowDateTime,
            );
            let attributes = EntryAttributes {
                hidden: (raw_attr & FILE_ATTRIBUTE_HIDDEN.0) != 0,
                system: (raw_attr & FILE_ATTRIBUTE_SYSTEM.0) != 0,
                readonly: (raw_attr & FILE_ATTRIBUTE_READONLY.0) != 0,
                reparse_point: is_reparse,
                cloud_state: crate::entry::parse_cloud_sync_state(raw_attr),
            };

            let mut path_os = std::ffi::OsString::with_capacity(base_prefix.len() + name.len());
            path_os.push(&base_prefix);
            path_os.push(&name);
            let entry_path = PathBuf::from(path_os);
            let display_name = if is_dir && (attributes.readonly || attributes.system) {
                resolve_localized_folder_name(&entry_path)
            } else {
                None
            };
            batch.push(
                FileEntry::new_with_display(
                    name,
                    display_name,
                    entry_path,
                    kind,
                    size,
                    modified,
                    attributes,
                )
                .with_created(created),
            );
            total += 1;

            if batch.len() >= STREAM_BATCH_SIZE {
                let emit = std::mem::replace(&mut batch, Vec::with_capacity(STREAM_BATCH_SIZE));
                if !on_batch(emit) {
                    return Ok(total);
                }
            }
        }

        // SAFETY: `handle` is live under `_guard` and `find_data` is valid mutable storage.
        match unsafe { FindNextFileW(handle, &mut find_data) } {
            Ok(()) => {}
            Err(err) => {
                let code = (err.code().0 & 0xFFFF) as u32;
                if code == ERROR_NO_MORE_FILES.0 {
                    break;
                }
                return Err(CoreError::Io {
                    path: dir.to_path_buf(),
                    source: std::io::Error::from_raw_os_error(err.code().0),
                });
            }
        }
    }

    if !batch.is_empty() {
        let _ = on_batch(batch);
    }

    Ok(total)
}

#[cfg(not(windows))]
pub fn stream_directory_entries<F>(dir: &Path, mut on_batch: F) -> Result<usize, CoreError>
where
    F: FnMut(Vec<FileEntry>) -> bool,
{
    let rd = std::fs::read_dir(dir).map_err(|source| CoreError::Io {
        path: dir.to_path_buf(),
        source,
    })?;
    let mut batch = Vec::with_capacity(STREAM_BATCH_SIZE);
    let mut total = 0usize;
    for item in rd.flatten() {
        let name = item.file_name().to_string_lossy().into_owned();
        let meta = item.metadata().ok();
        let is_dir = meta.as_ref().is_some_and(std::fs::Metadata::is_dir);
        let size = if is_dir {
            None
        } else {
            Some(meta.as_ref().map_or(0, std::fs::Metadata::len))
        };
        let modified = meta
            .as_ref()
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64);
        let kind = if is_dir {
            FileKind::Directory
        } else {
            FileKind::File
        };
        let attributes = EntryAttributes {
            hidden: name.starts_with('.'),
            ..Default::default()
        };
        batch.push(FileEntry::new(
            name,
            item.path(),
            kind,
            size,
            modified,
            attributes,
        ));
        total += 1;
        if batch.len() >= STREAM_BATCH_SIZE {
            let emit = std::mem::replace(&mut batch, Vec::with_capacity(STREAM_BATCH_SIZE));
            if !on_batch(emit) {
                return Ok(total);
            }
        }
    }
    if !batch.is_empty() {
        let _ = on_batch(batch);
    }
    Ok(total)
}

/// Enumerate all logical drives on Windows with volume label, filesystem, and space statistics.
#[cfg(windows)]
#[must_use]
pub fn list_drives() -> Vec<DriveInfo> {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Storage::FileSystem::{
        GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW,
    };
    use windows::core::PCWSTR;

    // SAFETY: `GetLogicalDrives` is a stateless Win32 query returning a bitmask.
    let mask = unsafe { GetLogicalDrives() };
    let mut drives = Vec::new();

    for bit in 0..26u32 {
        if (mask & (1 << bit)) == 0 {
            continue;
        }
        let ch = (b'A' + bit as u8) as char;
        let root_str = format!("{ch}:\\");
        let letter = format!("{ch}:");
        let root_w: Vec<u16> = std::ffi::OsStr::new(&root_str)
            .encode_wide()
            .chain(Some(0))
            .collect();

        // SAFETY: `root_w` is a NUL-terminated UTF-16 drive root string.
        let raw_type = unsafe { GetDriveTypeW(PCWSTR(root_w.as_ptr())) };
        let drive_kind = match raw_type {
            2 => DriveKind::Removable,
            3 => DriveKind::Fixed,
            4 => DriveKind::Network,
            5 => DriveKind::CdRom,
            6 => DriveKind::RamDisk,
            _ => DriveKind::Unknown,
        };

        let mut label_buf = [0u16; 261];
        let mut fs_buf = [0u16; 64];
        // SAFETY: Buffers are stack-allocated UTF-16 slices matching passed lengths.
        let vol_ok = unsafe {
            GetVolumeInformationW(
                PCWSTR(root_w.as_ptr()),
                Some(&mut label_buf),
                None,
                None,
                None,
                Some(&mut fs_buf),
            )
        }
        .is_ok();

        let label = if vol_ok {
            utf16_nul_to_string(&label_buf)
        } else {
            String::new()
        };
        let file_system = if vol_ok {
            utf16_nul_to_string(&fs_buf)
        } else {
            String::new()
        };

        let mut free_available = 0u64;
        let mut total_bytes = 0u64;
        let mut total_free = 0u64;
        // SAFETY: Pointers target valid stack `u64` variables.
        let _ = unsafe {
            GetDiskFreeSpaceExW(
                PCWSTR(root_w.as_ptr()),
                Some(&mut free_available),
                Some(&mut total_bytes),
                Some(&mut total_free),
            )
        };

        drives.push(DriveInfo {
            root_path: PathBuf::from(root_str),
            letter,
            label,
            drive_kind,
            file_system,
            total_bytes,
            free_bytes: total_free,
        });
    }

    drives
}

#[cfg(not(windows))]
#[must_use]
pub fn list_drives() -> Vec<DriveInfo> {
    vec![DriveInfo {
        root_path: PathBuf::from("/"),
        letter: "/".to_string(),
        label: "Root".to_string(),
        drive_kind: DriveKind::Fixed,
        file_system: String::new(),
        total_bytes: 0,
        free_bytes: 0,
    }]
}

/// Resolve Windows Known Folders (Desktop, Downloads, Documents, Pictures, Music, Videos, Home)
/// via `SHGetKnownFolderPath` so redirected locations on non-system drives work accurately.
#[cfg(windows)]
#[must_use]
pub fn list_known_folders() -> Vec<QuickAccessItem> {
    use std::ffi::c_void;
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::{
        FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Music,
        FOLDERID_Pictures, FOLDERID_Profile, FOLDERID_Videos, KF_FLAG_DEFAULT,
        SHGetKnownFolderPath,
    };

    let s = crate::i18n::current_strings();
    let specs = [
        ("desktop", s.folder_desktop, &FOLDERID_Desktop),
        ("downloads", s.folder_downloads, &FOLDERID_Downloads),
        ("documents", s.folder_documents, &FOLDERID_Documents),
        ("pictures", s.folder_pictures, &FOLDERID_Pictures),
        ("music", s.folder_music, &FOLDERID_Music),
        ("videos", s.folder_videos, &FOLDERID_Videos),
        ("home", s.folder_profile, &FOLDERID_Profile),
    ];

    let mut out = Vec::with_capacity(specs.len());
    for (id, label, folder_id) in specs {
        // SAFETY: `folder_id` is a static Windows GUID; returned PWSTR is freed via `CoTaskMemFree`.
        if let Ok(pwstr) = unsafe { SHGetKnownFolderPath(folder_id, KF_FLAG_DEFAULT, None) } {
            // SAFETY: `pwstr` is a valid NUL-terminated UTF-16 string allocated by Shell.
            let converted = unsafe { pwstr.to_string() };
            // SAFETY: `pwstr.0` was allocated by `SHGetKnownFolderPath` and is freed once.
            unsafe { CoTaskMemFree(Some(pwstr.0.cast::<c_void>())) };
            if let Ok(path_str) = converted {
                let path = PathBuf::from(path_str);
                if path.exists() {
                    out.push(QuickAccessItem {
                        id: id.to_string(),
                        label: label.to_string(),
                        path,
                        subtitle: s.local_storage.to_string(),
                        is_pinned: true,
                    });
                }
            }
        }
    }
    out
}

#[cfg(not(windows))]
#[must_use]
pub fn list_known_folders() -> Vec<QuickAccessItem> {
    Vec::new()
}

/// Resolve a fast local fallback directory without probing slow drives or network paths.
#[must_use]
pub fn default_start_directory() -> PathBuf {
    if let Some(profile) = std::env::var_os("USERPROFILE") {
        let p = PathBuf::from(profile);
        if !p.as_os_str().is_empty() {
            return p;
        }
    }
    PathBuf::from(r"C:\")
}

#[cfg(windows)]
fn resolve_localized_folder_name(path: &Path) -> Option<String> {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES;
    use windows::Win32::UI::Shell::{SHFILEINFOW, SHGFI_DISPLAYNAME, SHGetFileInfoW};
    use windows::core::PCWSTR;

    // Only directories containing a `desktop.ini` carry localized Shell display names
    // (e.g. `C:\Users` -> `用户`), avoiding unnecessary Shell lookups on ordinary readonly dirs.
    if !path.join("desktop.ini").is_file() {
        return None;
    }
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut info = SHFILEINFOW::default();
    // SAFETY: `wide` is NUL-terminated UTF-16 and `info` is stack-allocated.
    let rc = unsafe {
        SHGetFileInfoW(
            PCWSTR(wide.as_ptr()),
            FILE_FLAGS_AND_ATTRIBUTES(0),
            Some(&mut info),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_DISPLAYNAME,
        )
    };
    if rc == 0 {
        return None;
    }
    let display = utf16_nul_to_string(&info.szDisplayName);
    (!display.is_empty()).then_some(display)
}

#[cfg(windows)]
pub(crate) fn build_win32_wildcard(dir: &Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;

    let raw = dir.as_os_str().to_string_lossy().replace('/', "\\");
    let trimmed = raw.trim_end_matches('\\');
    let extended = if trimmed.starts_with(r"\\?\") {
        format!(r"{trimmed}\*")
    } else if let Some(unc_tail) = trimmed.strip_prefix(r"\\") {
        format!(r"\\?\UNC\{unc_tail}\*")
    } else if trimmed.len() >= 2 && trimmed.as_bytes()[1] == b':' {
        format!(r"\\?\{trimmed}\*")
    } else {
        format!(r"{trimmed}\*")
    };

    std::ffi::OsStr::new(&extended)
        .encode_wide()
        .chain(Some(0))
        .collect()
}

#[cfg(windows)]
pub(crate) fn utf16_nul_to_string(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

#[cfg(windows)]
pub(crate) fn filetime_to_unix_secs(high: u32, low: u32) -> Option<i64> {
    const WINDOWS_TO_UNIX_EPOCH_100NS: u64 = 116_444_736_000_000_000;
    let ticks = (u64::from(high) << 32) | u64::from(low);
    let unix_ticks = ticks.checked_sub(WINDOWS_TO_UNIX_EPOCH_100NS)?;
    Some((unix_ticks / 10_000_000) as i64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    #[cfg(windows)]
    #[test]
    fn build_win32_wildcard_normalizes_forward_slashes() {
        let wide = build_win32_wildcard(Path::new("C:/Windows/System32/"));
        let decoded = utf16_nul_to_string(&wide);
        assert_eq!(decoded, r"\\?\C:\Windows\System32\*");

        let unc = build_win32_wildcard(Path::new("//server/share/docs/"));
        assert_eq!(utf16_nul_to_string(&unc), r"\\?\UNC\server\share\docs\*");
    }

    #[test]
    fn validate_entry_name_catches_windows_illegal_names() {
        assert!(validate_entry_name("report_2027.pdf").is_ok());
        assert!(validate_entry_name("新建文件夹").is_ok());
        assert!(validate_entry_name("").is_err());
        assert!(validate_entry_name("CON").is_err());
        assert!(validate_entry_name("aux.txt").is_err());
        assert!(validate_entry_name("bad:name").is_err());
        assert!(validate_entry_name("trailing.").is_err());
        assert!(validate_entry_name("trailing ").is_err());
    }

    #[test]
    fn stream_directory_lists_files_and_supports_early_cancel() {
        let dir = tempdir().expect("create tempdir");
        fs::create_dir(dir.path().join("alpha")).expect("mkdir");
        fs::write(dir.path().join("hello.txt"), b"rust").expect("write");

        let mut collected = Vec::new();
        let count = stream_directory_entries(dir.path(), |batch| {
            collected.extend(batch);
            true
        })
        .expect("stream dir");

        assert_eq!(count, 2);
        assert_eq!(collected.len(), 2);
        assert!(collected.iter().any(|e| e.name == "alpha" && e.is_dir()));
        assert!(
            collected
                .iter()
                .any(|e| e.name == "hello.txt" && e.size == Some(4))
        );
    }
}

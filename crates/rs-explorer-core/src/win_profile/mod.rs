mod extras;
mod libraries;
mod shell_new;
mod shellbags;
#[cfg(windows)]
mod shellbags_reg;

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::entry::{DriveInfo, QuickAccessItem, RecentFileItem};
use crate::fs_win::list_known_folders;
use crate::i18n::current_strings;

pub use extras::{
    OneDriveFolder, WslDistro, detect_onedrive_folders, list_child_subdirectories, read_wsl_distros,
};
pub use libraries::{
    WindowsLibrary, read_windows_libraries, read_windows_links_favorites,
    read_windows_show_libraries_pref,
};
pub use shell_new::{
    ShellNewEntry, ShellNewKind, normalize_shell_new_ext, read_windows_shell_new_entries,
    sanitize_shell_new_stem,
};
pub use shellbags::{
    MAX_SHELLBAG_DEPTH, MAX_SHELLBAG_ENTRIES, ShItemSegment, decode_bag_view_mode,
    import_windows_shellbags, parse_shitemid_segment,
};

/// Read-only snapshot of native Windows File Explorer settings from
/// `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WindowsExplorerPrefs {
    pub show_hidden: bool,
    pub show_super_hidden: bool,
    pub hide_file_ext: bool,
    pub compact_mode: bool,
    pub launch_to_this_pc: bool,
    pub expand_to_current_folder: bool,
    pub show_libraries: bool,
}

/// Read the user's native Windows Explorer Advanced preferences without modifying the registry.
#[cfg(windows)]
#[must_use]
pub fn read_windows_explorer_prefs() -> WindowsExplorerPrefs {
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_READ, REG_DWORD, REG_VALUE_TYPE, RegCloseKey, RegOpenKeyExW,
        RegQueryValueExW,
    };
    use windows::core::w;

    struct KeyGuard(HKEY);
    impl Drop for KeyGuard {
        fn drop(&mut self) {
            if !self.0.is_invalid() {
                // SAFETY: Valid registry key opened by `RegOpenKeyExW`.
                let _ = unsafe { RegCloseKey(self.0) };
            }
        }
    }

    let mut hkey = HKEY::default();
    let subkey = w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced");
    // SAFETY: Read-only query on current user's Explorer Advanced settings.
    if unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, subkey, Some(0), KEY_READ, &mut hkey) }.is_err() {
        return WindowsExplorerPrefs::default();
    }
    let _guard = KeyGuard(hkey);

    let read_dword = |name: windows::core::PCWSTR| -> Option<u32> {
        let mut kind = REG_VALUE_TYPE::default();
        let mut val = 0u32;
        let mut len = std::mem::size_of::<u32>() as u32;
        // SAFETY: `val` is 4-byte stack storage matching `len`.
        let status = unsafe {
            RegQueryValueExW(
                hkey,
                name,
                None,
                Some(&mut kind),
                Some((&mut val as *mut u32).cast::<u8>()),
                Some(&mut len),
            )
        };
        (status.is_ok() && kind == REG_DWORD).then_some(val)
    };

    WindowsExplorerPrefs {
        // Windows `Hidden`: 1 = show hidden files, 2 = do not show hidden files.
        show_hidden: read_dword(w!("Hidden")) == Some(1),
        // Windows `ShowSuperHidden`: 1 = show protected OS files (`Hidden + System`), 0 = hide.
        show_super_hidden: read_dword(w!("ShowSuperHidden")) == Some(1),
        hide_file_ext: read_dword(w!("HideFileExt")).is_some_and(|v| v != 0),
        compact_mode: read_dword(w!("UseCompactMode")) == Some(1),
        // Windows `LaunchTo`: 1 = This PC, 2 = Home / Quick Access.
        launch_to_this_pc: read_dword(w!("LaunchTo")) == Some(1),
        // Windows `NavPaneExpandToCurrentFolder`: 1 = auto-expand tree to open folder.
        expand_to_current_folder: read_dword(w!("NavPaneExpandToCurrentFolder")) == Some(1),
        show_libraries: read_windows_show_libraries_pref(),
    }
}

#[cfg(not(windows))]
#[must_use]
pub fn read_windows_explorer_prefs() -> WindowsExplorerPrefs {
    WindowsExplorerPrefs::default()
}

/// Read the user's authentic Windows 11 Quick Access folder list (pinned + frequent folders)
/// verbatim via read-only COM Shell namespace `shell:::{679f85cb-0220-4080-b29b-5540cc05aab6}`,
/// falling back to Known Folders only if COM enumeration itself fails.
#[must_use]
pub fn read_windows_quick_access(drives: &[DriveInfo]) -> Vec<QuickAccessItem> {
    let known = list_known_folders();
    #[cfg(windows)]
    {
        if let Ok(native) = enumerate_quick_access_shell_folders(&known, drives) {
            return native;
        }
    }
    let _ = drives;
    known
}

/// Read the user's authentic Windows Recent Files list verbatim (read-only) via Windows Shell
/// `shell:::{22877a6d-37a1-461a-91b0-dbda5aaebc99}`, resolving real file targets off the UI thread.
#[must_use]
pub fn read_windows_recent_files(drives: &[DriveInfo], limit: usize) -> Vec<RecentFileItem> {
    #[cfg(windows)]
    {
        enumerate_recent_shell_files(drives, limit)
    }
    #[cfg(not(windows))]
    {
        let _ = (drives, limit);
        Vec::new()
    }
}

/// Format a concise Windows 11 Home location subtitle (e.g. `Contoso\.config` or `Data (D:)\...`).
#[must_use]
pub fn format_location_subtitle(path: &Path, drives: &[DriveInfo]) -> String {
    let Some(parent) = path.parent() else {
        return path.to_string_lossy().into_owned();
    };
    if let Ok(profile) = std::env::var("USERPROFILE") {
        let profile_path = PathBuf::from(&profile);
        if parent == profile_path {
            return profile_path
                .file_name()
                .map_or(profile, |n| n.to_string_lossy().into_owned());
        }
        if let Ok(rel) = parent.strip_prefix(&profile_path) {
            let user = profile_path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let rel_str = rel.to_string_lossy();
            if !user.is_empty() && !rel_str.is_empty() {
                return format!("{user}\\{rel_str}");
            }
        }
    }

    let parent_str = parent.to_string_lossy();
    if parent_str.len() >= 2 && parent_str.as_bytes()[1] == b':' {
        let drive_prefix = &parent_str[..2];
        if let Some(drive) = drives
            .iter()
            .find(|d| d.letter.eq_ignore_ascii_case(drive_prefix))
        {
            let rest = parent_str[2..].trim_start_matches('\\');
            return if rest.is_empty() {
                drive.display_name()
            } else {
                format!("{}\\{rest}", drive.display_name())
            };
        }
    }

    parent_str.into_owned()
}

#[cfg(windows)]
fn enumerate_quick_access_shell_folders(
    known: &[QuickAccessItem],
    drives: &[DriveInfo],
) -> Result<Vec<QuickAccessItem>, ()> {
    use windows::Win32::System::SystemServices::{SFGAO_FOLDER, SFGAO_STREAM};
    use windows::Win32::UI::Shell::{
        BHID_EnumItems, IEnumShellItems, IShellItem, SHCreateItemFromParsingName,
        SIGDN_FILESYSPATH, SIGDN_NORMALDISPLAY,
    };
    use windows::core::w;

    let _com = ComGuard::init();
    let s = current_strings();

    // Windows 10/11 Quick Access Shell folder GUID (strictly read-only enumeration).
    let qa_root: IShellItem = match unsafe {
        // SAFETY: Static UTF-16 Shell CLSID string for Windows Quick Access.
        SHCreateItemFromParsingName(w!("shell:::{679f85cb-0220-4080-b29b-5540cc05aab6}"), None)
    } {
        Ok(item) => item,
        Err(_) => return Err(()),
    };

    // SAFETY: Valid `IShellItem`; binds read-only item enumerator.
    let enumerator: IEnumShellItems = match unsafe { qa_root.BindToHandler(None, &BHID_EnumItems) }
    {
        Ok(en) => en,
        Err(_) => return Err(()),
    };

    let mut out = Vec::new();
    let mut seen_paths = HashSet::new();
    let mut slot: [Option<IShellItem>; 1] = [None];
    let pinned_pkey = query_home_is_pinned_key();

    loop {
        let mut fetched = 0u32;
        // SAFETY: `slot` is valid mutable output slice of length 1.
        let hr = unsafe { enumerator.Next(&mut slot, Some(&mut fetched)) };
        if hr.is_err() || fetched == 0 {
            break;
        }
        let Some(item) = slot[0].take() else {
            break;
        };

        // Keep genuine filesystem folders only for Quick Access cards & sidebar pins;
        // exclude compressed archives like `.zip` which carry `SFGAO_FOLDER | SFGAO_STREAM`.
        // SAFETY: Valid `IShellItem`.
        let attrs = unsafe { item.GetAttributes(SFGAO_FOLDER | SFGAO_STREAM) }.unwrap_or_default();
        if (attrs & SFGAO_FOLDER).0 == 0 || (attrs & SFGAO_STREAM).0 != 0 {
            continue;
        }

        let Some(path_str) = shell_item_display_name(&item, SIGDN_FILESYSPATH) else {
            continue;
        };
        let path = PathBuf::from(&path_str);
        let dedup_key = path_str.to_lowercase();
        if !seen_paths.insert(dedup_key) {
            continue;
        }

        let display_name =
            shell_item_display_name(&item, SIGDN_NORMALDISPLAY).unwrap_or_else(|| {
                path.file_name()
                    .map_or_else(|| path_str.clone(), |n| n.to_string_lossy().into_owned())
            });

        let known_match = known
            .iter()
            .find(|k| k.path.to_string_lossy().eq_ignore_ascii_case(&path_str));
        let real_pinned = pinned_pkey
            .and_then(|key| query_shell_item_bool(&item, &key))
            .unwrap_or(false);
        let (id, subtitle) = if let Some(km) = known_match {
            (km.id.clone(), s.local_storage.to_string())
        } else {
            (
                format!("qa-{}", out.len()),
                format_location_subtitle(&path, drives),
            )
        };

        out.push(QuickAccessItem {
            id,
            label: display_name,
            path,
            subtitle,
            is_pinned: real_pinned,
        });
        if out.len() >= 64 {
            break;
        }
    }

    Ok(out)
}

#[cfg(windows)]
fn query_home_is_pinned_key() -> Option<windows::Win32::Foundation::PROPERTYKEY> {
    use windows::Win32::Foundation::PROPERTYKEY;
    use windows::Win32::UI::Shell::PropertiesSystem::PSGetPropertyKeyFromName;
    use windows::core::w;

    let mut key = PROPERTYKEY::default();
    // SAFETY: Queries Windows' canonical property key for `System.Home.IsPinned`.
    unsafe { PSGetPropertyKeyFromName(w!("System.Home.IsPinned"), &mut key) }.ok()?;
    Some(key)
}

#[cfg(windows)]
fn query_shell_item_bool(
    item: &windows::Win32::UI::Shell::IShellItem,
    key: &windows::Win32::Foundation::PROPERTYKEY,
) -> Option<bool> {
    use windows::Win32::UI::Shell::IShellItem2;
    use windows::core::Interface;

    let item2: IShellItem2 = item.cast().ok()?;
    // SAFETY: Valid `IShellItem2` queried with canonical `PROPERTYKEY`.
    let val = unsafe { item2.GetBool(key) }.ok()?;
    Some(val.as_bool())
}

#[cfg(windows)]
fn enumerate_recent_shell_files(drives: &[DriveInfo], limit: usize) -> Vec<RecentFileItem> {
    use windows::Win32::System::SystemServices::SFGAO_FOLDER;
    use windows::Win32::UI::Shell::{
        BHID_EnumItems, IEnumShellItems, IShellItem, SHCreateItemFromParsingName,
        SIGDN_FILESYSPATH, SIGDN_NORMALDISPLAY,
    };
    use windows::core::w;

    if limit == 0 {
        return Vec::new();
    }

    let _com = ComGuard::init();
    // Windows native Recent Items virtual folder (resolves targets read-only without mutating history).
    let recent_root: IShellItem = match unsafe {
        // SAFETY: Static UTF-16 Shell CLSID for Recent Folders/Items.
        SHCreateItemFromParsingName(w!("shell:::{22877a6d-37a1-461a-91b0-dbda5aaebc99}"), None)
    } {
        Ok(item) => item,
        Err(_) => return Vec::new(),
    };

    // SAFETY: Valid `IShellItem`; binds read-only item enumerator.
    let enumerator: IEnumShellItems =
        match unsafe { recent_root.BindToHandler(None, &BHID_EnumItems) } {
            Ok(en) => en,
            Err(_) => return Vec::new(),
        };

    let mut items = Vec::new();
    let mut seen = HashSet::new();
    let mut slot: [Option<IShellItem>; 1] = [None];
    let accessed_pkey = query_property_key(w!("System.DateAccessed"));

    // Cap raw scan so very large Windows Recent folders stay sub-10ms.
    for _ in 0..80 {
        let mut fetched = 0u32;
        // SAFETY: `slot` is valid mutable output slice of length 1.
        let hr = unsafe { enumerator.Next(&mut slot, Some(&mut fetched)) };
        if hr.is_err() || fetched == 0 {
            break;
        }
        let Some(item) = slot[0].take() else {
            break;
        };

        // SAFETY: Valid `IShellItem`.
        let attrs = unsafe { item.GetAttributes(SFGAO_FOLDER) }.unwrap_or_default();
        if (attrs & SFGAO_FOLDER).0 != 0 {
            continue;
        }

        let Some(path_str) = shell_item_display_name(&item, SIGDN_FILESYSPATH) else {
            continue;
        };
        // Skip UNC/offline network targets here so Home startup can never stall on offline shares.
        if path_str.starts_with(r"\\") {
            continue;
        }
        if !seen.insert(path_str.to_lowercase()) {
            continue;
        }

        let path = PathBuf::from(&path_str);
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .or_else(|| shell_item_display_name(&item, SIGDN_NORMALDISPLAY))
            .unwrap_or_else(|| path_str.clone());
        let extension = path
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        // Read authentic Windows Shell `System.DateAccessed` directly from the Recent item;
        // leave `None` if unavailable rather than misreporting modified time as access time.
        let accessed_unix_secs = accessed_pkey
            .as_ref()
            .and_then(|key| query_shell_item_filetime_unix(&item, key));
        let location_label = format_location_subtitle(&path, drives);

        items.push(RecentFileItem {
            name,
            path,
            extension,
            location_label,
            accessed_unix_secs,
            is_dir: false,
        });
        if items.len() >= limit {
            break;
        }
    }

    items.sort_by_key(|a| std::cmp::Reverse(a.accessed_unix_secs));
    items
}

#[cfg(windows)]
fn query_property_key(
    name: windows::core::PCWSTR,
) -> Option<windows::Win32::Foundation::PROPERTYKEY> {
    use windows::Win32::Foundation::PROPERTYKEY;
    use windows::Win32::UI::Shell::PropertiesSystem::PSGetPropertyKeyFromName;

    let mut key = PROPERTYKEY::default();
    // SAFETY: Queries Windows' canonical `PROPERTYKEY` for a static property name.
    unsafe { PSGetPropertyKeyFromName(name, &mut key) }.ok()?;
    Some(key)
}

#[cfg(windows)]
fn query_shell_item_filetime_unix(
    item: &windows::Win32::UI::Shell::IShellItem,
    key: &windows::Win32::Foundation::PROPERTYKEY,
) -> Option<i64> {
    use windows::Win32::UI::Shell::IShellItem2;
    use windows::core::Interface;

    const WINDOWS_TO_UNIX_EPOCH_100NS: u64 = 116_444_736_000_000_000;
    let item2: IShellItem2 = item.cast().ok()?;
    // SAFETY: Valid `IShellItem2` queried with canonical `PROPERTYKEY`.
    let ft = unsafe { item2.GetFileTime(key) }.ok()?;
    let ticks = (u64::from(ft.dwHighDateTime) << 32) | u64::from(ft.dwLowDateTime);
    let unix_ticks = ticks.checked_sub(WINDOWS_TO_UNIX_EPOCH_100NS)?;
    Some((unix_ticks / 10_000_000) as i64)
}

#[cfg(windows)]
fn shell_item_display_name(
    item: &windows::Win32::UI::Shell::IShellItem,
    sigdn: windows::Win32::UI::Shell::SIGDN,
) -> Option<String> {
    use std::ffi::c_void;
    use windows::Win32::System::Com::CoTaskMemFree;

    // SAFETY: `item` is valid; returned PWSTR is freed immediately via `CoTaskMemFree`.
    let pwstr = unsafe { item.GetDisplayName(sigdn) }.ok()?;
    // SAFETY: `pwstr` is valid NUL-terminated UTF-16 allocated by COM.
    let converted = unsafe { pwstr.to_string() }.ok();
    // SAFETY: Frees COM-allocated string exactly once.
    unsafe { CoTaskMemFree(Some(pwstr.0.cast::<c_void>())) };
    converted.filter(|s| !s.is_empty())
}

#[cfg(windows)]
struct ComGuard(bool);

#[cfg(windows)]
impl ComGuard {
    fn init() -> Self {
        use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
        // SAFETY: Initialize COM STA apartment if not already initialized on this worker thread.
        Self(unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok())
    }
}

#[cfg(windows)]
impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: Matches successful `CoInitializeEx` on this thread.
            unsafe { windows::Win32::System::Com::CoUninitialize() };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entry::DriveKind;

    #[test]
    fn formats_drive_and_user_profile_subtitles_cleanly() {
        let drives = vec![DriveInfo {
            root_path: PathBuf::from(r"D:\"),
            letter: "D:".to_string(),
            label: "新加卷".to_string(),
            drive_kind: DriveKind::Fixed,
            file_system: "NTFS".to_string(),
            total_bytes: 1000,
            free_bytes: 500,
        }];
        let sub = format_location_subtitle(Path::new(r"D:\Program Files\Modules"), &drives);
        assert_eq!(sub, r"新加卷 (D:)\Program Files");
        let root_child = format_location_subtitle(Path::new(r"D:\ContosoApp"), &drives);
        assert_eq!(root_child, "新加卷 (D:)");
    }

    #[test]
    fn reads_windows_explorer_prefs_and_quick_access_safely() {
        let _prefs = read_windows_explorer_prefs();
        let drives = crate::fs_win::list_drives();
        let _qa = read_windows_quick_access(&drives);
        let _recent = read_windows_recent_files(&drives, 10);
    }
}

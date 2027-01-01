use std::path::{Path, PathBuf};

use crate::fs_win::stream_directory_entries;
use crate::sort::natural_cmp;

/// Installed WSL Linux distribution discovered read-only from Windows Registry (`Lxss`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WslDistro {
    pub name: String,
    pub root_path: PathBuf,
}

/// Detected OneDrive sync root folder from Windows user environment variables.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OneDriveFolder {
    pub label: String,
    pub path: PathBuf,
}

/// Read installed WSL distributions from `HKCU\Software\Microsoft\Windows\CurrentVersion\Lxss`
/// without spawning `wsl.exe` (zero process overhead, zero WSL VM wake-up).
#[must_use]
pub fn read_wsl_distros() -> Vec<WslDistro> {
    #[cfg(windows)]
    {
        read_wsl_distros_windows()
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

/// Detect configured OneDrive roots (`OneDrive`, `OneDriveConsumer`, `OneDriveCommercial`).
#[must_use]
pub fn detect_onedrive_folders() -> Vec<OneDriveFolder> {
    let mut found: Vec<OneDriveFolder> = Vec::new();
    for var in ["OneDrive", "OneDriveConsumer", "OneDriveCommercial"] {
        let Ok(raw) = std::env::var(var) else {
            continue;
        };
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let path = PathBuf::from(trimmed);
        if !path.is_dir() {
            continue;
        }
        if found.iter().any(|existing| {
            existing
                .path
                .as_os_str()
                .to_string_lossy()
                .eq_ignore_ascii_case(trimmed)
        }) {
            continue;
        }
        let label = path.file_name().map_or_else(
            || "OneDrive".to_string(),
            |n| n.to_string_lossy().into_owned(),
        );
        found.push(OneDriveFolder { label, path });
    }
    found
}

/// Fast background child-directory listing for expandable sidebar tree nodes (directories only).
/// Mirrors Windows Explorer's `show_hidden` & `show_super_hidden` rules identically to the main list.
#[must_use]
pub fn list_child_subdirectories(
    parent: &Path,
    show_hidden: bool,
    show_super_hidden: bool,
    limit: usize,
) -> Vec<(String, PathBuf)> {
    let mut dirs = Vec::new();
    let _ = stream_directory_entries(parent, |batch| {
        for entry in batch {
            if !entry.is_dir() {
                continue;
            }
            if !show_hidden && entry.attributes.hidden {
                continue;
            }
            if !show_super_hidden && entry.attributes.hidden && entry.attributes.system {
                continue;
            }
            dirs.push((entry.display_label().to_string(), entry.path));
            if dirs.len() >= limit {
                return false;
            }
        }
        true
    });
    dirs.sort_by(|a, b| natural_cmp(&a.0, &b.0));
    dirs
}

#[cfg(windows)]
fn read_wsl_distros_windows() -> Vec<WslDistro> {
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_READ, RRF_RT_REG_SZ, RegCloseKey, RegEnumKeyExW, RegGetValueW,
        RegOpenKeyExW,
    };
    use windows::core::{PCWSTR, PWSTR, w};

    struct RegKeyGuard(HKEY);
    impl Drop for RegKeyGuard {
        fn drop(&mut self) {
            // SAFETY: Valid registry key opened by `RegOpenKeyExW`.
            let _ = unsafe { RegCloseKey(self.0) };
        }
    }

    let mut root_key = HKEY::default();
    // SAFETY: Standard read-only registry open on current user's `Lxss` key.
    let rc = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Lxss"),
            Some(0),
            KEY_READ,
            &mut root_key,
        )
    };
    if rc.is_err() {
        return Vec::new();
    }
    let _root_guard = RegKeyGuard(root_key);

    let mut distros = Vec::new();
    let mut idx = 0u32;
    loop {
        let mut sub_name = [0u16; 256];
        let mut sub_len = sub_name.len() as u32;
        // SAFETY: Enumerating subkey names into stack UTF-16 buffer.
        let er = unsafe {
            RegEnumKeyExW(
                root_key,
                idx,
                Some(PWSTR(sub_name.as_mut_ptr())),
                &mut sub_len,
                None,
                None,
                None,
                None,
            )
        };
        if er.is_err() {
            break;
        }
        idx += 1;

        let mut val_buf = [0u16; 256];
        let mut byte_len = (val_buf.len() * 2) as u32;
        // SAFETY: Reading `DistributionName` REG_SZ value from subkey.
        let vr = unsafe {
            RegGetValueW(
                root_key,
                PCWSTR(sub_name.as_ptr()),
                w!("DistributionName"),
                RRF_RT_REG_SZ,
                None,
                Some(val_buf.as_mut_ptr().cast()),
                Some(&mut byte_len),
            )
        };
        if vr.is_ok() && byte_len >= 2 {
            let units = (byte_len as usize / 2).min(val_buf.len());
            let end = val_buf[..units]
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(units);
            let name = String::from_utf16_lossy(&val_buf[..end]).trim().to_string();
            if !name.is_empty() && !distros.iter().any(|d: &WslDistro| d.name == name) {
                let root_path = PathBuf::from(format!(r"\\wsl.localhost\{name}"));
                distros.push(WslDistro { name, root_path });
            }
        }
    }
    distros.sort_by(|a, b| natural_cmp(&a.name, &b.name));
    distros
}

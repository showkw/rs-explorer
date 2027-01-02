use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use super::jump_list::APP_USER_MODEL_ID;

/// Sanitize a localized taskbar display name for `PKEY_AppUserModel_RelaunchDisplayNameResource`.
/// Rejects empty/oversized strings, control characters, BiDi spoofing characters, and a leading `@`
/// (which Windows `SHLoadIndirectString` would otherwise interpret as an indirect DLL resource path).
#[must_use]
pub fn sanitize_taskbar_display_name(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 128 || trimmed.starts_with('@') {
        return None;
    }
    if trimmed.chars().any(|c| {
        c.is_control()
            || matches!(
                c,
                '\u{061C}'
                    | '\u{200E}'
                    | '\u{200F}'
                    | '\u{202A}'..='\u{202E}'
                    | '\u{2066}'..='\u{2069}'
            )
    }) {
        return None;
    }
    Some(trimmed.to_string())
}

fn validated_local_exe_str(exe: &Path) -> Option<&str> {
    if !exe.is_absolute() {
        return None;
    }
    let raw = exe.to_str()?;
    let bytes = raw.as_bytes();
    if raw.is_empty()
        || raw.len() > 4096
        || raw.starts_with('@')
        || raw.starts_with(r"\\")
        || raw.starts_with("//")
        || raw.contains('"')
        || raw.ends_with('\\')
        || raw.bytes().any(|b| b < 0x20 || b == 0x7f)
    {
        return None;
    }
    if !(bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && bytes[2] == b'\\')
    {
        return None;
    }
    Some(raw)
}

/// Format `PKEY_AppUserModel_RelaunchCommand` as a safely quoted local drive-letter executable path.
/// Rejects UNC shares, relative paths, embedded quotes (CreateProcessW truncation), and control chars.
#[must_use]
pub fn format_relaunch_command(exe: &Path) -> Option<String> {
    let raw = validated_local_exe_str(exe)?;
    Some(format!("\"{raw}\""))
}

/// Format `PKEY_AppUserModel_RelaunchIconResource` (`"<exe>,0"`), rejecting relative, UNC,
/// indirect `@`, embedded quotes, and control-character paths so the taskbar never probes SMB.
#[must_use]
pub fn format_relaunch_icon_resource(exe: &Path) -> Option<String> {
    let raw = validated_local_exe_str(exe)?;
    Some(format!("{raw},0"))
}

/// Attach `rs-explorer`'s relaunch command, embedded icon resource, localized display name, and
/// AppUserModelID to a live top-level HWND so Windows 11 Taskbar Jump Lists and newly pinned
/// shortcuts display `"RS 文件资源管理器"` / `"RS File Explorer"` instead of the raw `.exe` name.
pub fn apply_window_taskbar_identity(hwnd_raw: isize, display_name: &str) -> bool {
    let Some(clean_name) = sanitize_taskbar_display_name(display_name) else {
        return false;
    };
    #[cfg(windows)]
    {
        static CACHED_EXE: OnceLock<Option<PathBuf>> = OnceLock::new();
        let Some(exe) = CACHED_EXE.get_or_init(|| std::env::current_exe().ok()) else {
            return false;
        };
        apply_window_taskbar_identity_with_exe(hwnd_raw, &clean_name, exe)
    }
    #[cfg(not(windows))]
    {
        let _ = (hwnd_raw, clean_name);
        false
    }
}

/// Remove per-window `PKEY_AppUserModel_*` properties (`VT_EMPTY`) right before closing `hwnd_raw`
/// per MSDN `SHGetPropertyStoreForWindow` remarks so multi-window open/close cycles never leak.
pub fn clear_window_taskbar_identity(hwnd_raw: isize) {
    #[cfg(windows)]
    {
        use windows::Win32::UI::Shell::PropertiesSystem::{
            IPropertyStore, SHGetPropertyStoreForWindow,
        };

        let Some(hwnd) = owned_live_hwnd(hwnd_raw) else {
            return;
        };
        // SAFETY: `hwnd` is a verified live window owned by the current process.
        if let Ok(store) = unsafe { SHGetPropertyStoreForWindow::<IPropertyStore>(hwnd) } {
            clear_store_properties(&store);
        }
    }
    #[cfg(not(windows))]
    let _ = hwnd_raw;
}

#[cfg(windows)]
fn clear_store_properties(store: &windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore) {
    use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
    let empty = PROPVARIANT::default();
    // SAFETY: Clearing each AppUserModel property to `VT_EMPTY` frees its Win32 window prop.
    unsafe {
        for key in [
            &PKEY_APP_USER_MODEL_RELAUNCH_DISPLAY_NAME_RESOURCE,
            &PKEY_APP_USER_MODEL_RELAUNCH_ICON_RESOURCE,
            &PKEY_APP_USER_MODEL_RELAUNCH_COMMAND,
            &PKEY_APP_USER_MODEL_ID,
        ] {
            let _ = store.SetValue(key, &empty);
        }
    }
}

#[cfg(windows)]
const PKEY_APP_USER_MODEL_RELAUNCH_COMMAND: windows::Win32::Foundation::PROPERTYKEY =
    windows::Win32::Foundation::PROPERTYKEY {
        fmtid: windows::core::GUID::from_u128(0x9F4C_2855_9F79_4B39_A8D0_E1D4_2DE1_D5F3),
        pid: 2,
    };

#[cfg(windows)]
const PKEY_APP_USER_MODEL_RELAUNCH_ICON_RESOURCE: windows::Win32::Foundation::PROPERTYKEY =
    windows::Win32::Foundation::PROPERTYKEY {
        fmtid: windows::core::GUID::from_u128(0x9F4C_2855_9F79_4B39_A8D0_E1D4_2DE1_D5F3),
        pid: 3,
    };

#[cfg(windows)]
const PKEY_APP_USER_MODEL_RELAUNCH_DISPLAY_NAME_RESOURCE: windows::Win32::Foundation::PROPERTYKEY =
    windows::Win32::Foundation::PROPERTYKEY {
        fmtid: windows::core::GUID::from_u128(0x9F4C_2855_9F79_4B39_A8D0_E1D4_2DE1_D5F3),
        pid: 4,
    };

#[cfg(windows)]
const PKEY_APP_USER_MODEL_ID: windows::Win32::Foundation::PROPERTYKEY =
    windows::Win32::Foundation::PROPERTYKEY {
        fmtid: windows::core::GUID::from_u128(0x9F4C_2855_9F79_4B39_A8D0_E1D4_2DE1_D5F3),
        pid: 5,
    };

#[cfg(windows)]
fn owned_live_hwnd(hwnd_raw: isize) -> Option<windows::Win32::Foundation::HWND> {
    use std::ffi::c_void;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{GetWindowThreadProcessId, IsWindow};

    if hwnd_raw == 0 {
        return None;
    }
    let hwnd = HWND(hwnd_raw as *mut c_void);
    // SAFETY: Verifies `hwnd` is a valid live window handle belonging to our own process.
    if !unsafe { IsWindow(Some(hwnd)) }.as_bool() {
        return None;
    }
    let mut pid = 0u32;
    // SAFETY: Writes owning process ID of verified `hwnd` into stack variable.
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    (pid == std::process::id()).then_some(hwnd)
}

#[cfg(windows)]
fn apply_window_taskbar_identity_with_exe(hwnd_raw: isize, clean_name: &str, exe: &Path) -> bool {
    use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
    use windows::Win32::UI::Shell::PropertiesSystem::{
        IPropertyStore, SHGetPropertyStoreForWindow,
    };

    let Some(hwnd) = owned_live_hwnd(hwnd_raw) else {
        return false;
    };
    let Some(relaunch_cmd) = format_relaunch_command(exe) else {
        return false;
    };
    let Some(icon_res) = format_relaunch_icon_resource(exe) else {
        return false;
    };
    // SAFETY: `hwnd` is verified live and owned by this process.
    let Ok(store) = (unsafe { SHGetPropertyStoreForWindow::<IPropertyStore>(hwnd) }) else {
        return false;
    };

    let cmd_val = PROPVARIANT::from(relaunch_cmd.as_str());
    let icon_val = PROPVARIANT::from(icon_res.as_str());
    let name_val = PROPVARIANT::from(clean_name);
    let id_val = PROPVARIANT::from(APP_USER_MODEL_ID);

    // Per MSDN: write RelaunchCommand, RelaunchIconResource & RelaunchDisplayNameResource BEFORE
    // `PKEY_AppUserModel_ID` so the taskbar reads complete metadata on first grouping; roll back
    // partial writes cleanly if any property fails.
    // SAFETY: Window property stores apply `SetValue` immediately without needing `Commit`.
    let ok = unsafe {
        store
            .SetValue(&PKEY_APP_USER_MODEL_RELAUNCH_COMMAND, &cmd_val)
            .is_ok()
            && store
                .SetValue(&PKEY_APP_USER_MODEL_RELAUNCH_ICON_RESOURCE, &icon_val)
                .is_ok()
            && store
                .SetValue(
                    &PKEY_APP_USER_MODEL_RELAUNCH_DISPLAY_NAME_RESOURCE,
                    &name_val,
                )
                .is_ok()
            && store.SetValue(&PKEY_APP_USER_MODEL_ID, &id_val).is_ok()
    };
    if !ok {
        clear_store_properties(&store);
    }
    ok
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn taskbar_display_name_command_and_icon_reject_injection_quotes_and_unc() {
        assert_eq!(
            sanitize_taskbar_display_name("  RS 文件资源管理器  "),
            Some("RS 文件资源管理器".to_string())
        );
        assert_eq!(
            sanitize_taskbar_display_name("RS File Explorer"),
            Some("RS File Explorer".to_string())
        );
        // Leading `@` triggers SHLoadIndirectString DLL loading and MUST be blocked!
        assert_eq!(sanitize_taskbar_display_name("@C:\\evil.dll,-101"), None);
        assert_eq!(sanitize_taskbar_display_name("   "), None);
        assert_eq!(sanitize_taskbar_display_name("RS\nEvil"), None);
        assert_eq!(sanitize_taskbar_display_name("RS\u{202E}Evil"), None);

        assert_eq!(
            format_relaunch_command(Path::new(r"D:\Apps\RS Explorer\rs-explorer.exe")),
            Some(r#""D:\Apps\RS Explorer\rs-explorer.exe""#.to_string())
        );
        assert_eq!(
            format_relaunch_command(Path::new(r"\\smb\share\rs-explorer.exe")),
            None
        );
        assert_eq!(
            format_relaunch_command(Path::new(r#"D:\bad"dir\rs-explorer.exe"#)),
            None
        );

        assert_eq!(
            format_relaunch_icon_resource(Path::new(r"D:\Apps\rs-explorer.exe")),
            Some(r"D:\Apps\rs-explorer.exe,0".to_string())
        );
        assert_eq!(
            format_relaunch_icon_resource(Path::new(r"\\smb\share\rs-explorer.exe")),
            None
        );
        assert_eq!(
            format_relaunch_icon_resource(Path::new("relative.exe")),
            None
        );
    }

    #[cfg(windows)]
    #[test]
    fn window_taskbar_identity_round_trip_and_cleanup_on_live_hwnd() {
        use std::os::windows::ffi::OsStrExt;
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::Shell::PropertiesSystem::{
            IPropertyStore, SHGetPropertyStoreForWindow,
        };
        use windows::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, HWND_MESSAGE, WINDOW_EX_STYLE, WINDOW_STYLE,
        };
        use windows::core::PCWSTR;

        let to_wide = |s: &str| -> Vec<u16> {
            std::ffi::OsStr::new(s)
                .encode_wide()
                .chain(Some(0))
                .collect()
        };
        let cls = to_wide("STATIC");
        let title = to_wide("rs-explorer-prop-test");
        // SAFETY: Creates a temporary message-only test window owned by this test process.
        let hwnd = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                PCWSTR(cls.as_ptr()),
                PCWSTR(title.as_ptr()),
                WINDOW_STYLE(0),
                0,
                0,
                0,
                0,
                Some(HWND_MESSAGE),
                None,
                None,
                None,
            )
        }
        .expect("create message window");

        struct HwndGuard(HWND);
        impl Drop for HwndGuard {
            fn drop(&mut self) {
                // SAFETY: Destroys our test-owned temporary window.
                let _ = unsafe { DestroyWindow(self.0) };
            }
        }
        let _guard = HwndGuard(hwnd);

        let raw = hwnd.0 as isize;
        assert!(apply_window_taskbar_identity(raw, "RS 文件资源管理器"));

        // SAFETY: Reads back properties we just wrote on our live test window.
        let store: IPropertyStore =
            unsafe { SHGetPropertyStoreForWindow(hwnd) }.expect("open prop store");
        // SAFETY: `GetValue` on valid `IPropertyStore`.
        let name_val =
            unsafe { store.GetValue(&PKEY_APP_USER_MODEL_RELAUNCH_DISPLAY_NAME_RESOURCE) }
                .expect("read display name");
        assert_eq!(name_val.to_string(), "RS 文件资源管理器");
        // SAFETY: `GetValue` on valid `IPropertyStore`.
        let id_val = unsafe { store.GetValue(&PKEY_APP_USER_MODEL_ID) }.expect("read app id");
        assert_eq!(id_val.to_string(), APP_USER_MODEL_ID);

        clear_window_taskbar_identity(raw);
        // SAFETY: `GetValue` after `clear_window_taskbar_identity` must return empty.
        let cleared =
            unsafe { store.GetValue(&PKEY_APP_USER_MODEL_RELAUNCH_DISPLAY_NAME_RESOURCE) }
                .expect("read cleared");
        assert!(cleared.is_empty());
    }
}

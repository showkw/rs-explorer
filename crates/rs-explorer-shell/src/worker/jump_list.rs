use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::ShellError;

/// Isolated Application User Model ID so `rs-explorer`'s Taskbar Jump List NEVER modifies or
/// collides with native Windows `explorer.exe`'s own Jump List.
pub const APP_USER_MODEL_ID: &str = "showkw.rs-explorer.Desktop";

const MAX_JUMP_ITEMS_PER_CATEGORY: usize = 10;

/// Single folder/drive destination rendered inside the Windows 11 Taskbar Jump List.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JumpListEntry {
    pub label: String,
    pub path: PathBuf,
}

static LAST_JUMP_LIST_SIGNATURE: Mutex<Option<String>> = Mutex::new(None);

/// Bind this process to [`APP_USER_MODEL_ID`] before creating any top-level window so Windows 11
/// groups all `rs-explorer` windows cleanly and attaches our custom Jump List to the taskbar icon.
pub fn set_app_user_model_id() {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;
        use windows::core::PCWSTR;

        let wide: Vec<u16> = std::ffi::OsStr::new(APP_USER_MODEL_ID)
            .encode_wide()
            .chain(Some(0))
            .collect();
        // SAFETY: `wide` is a NUL-terminated UTF-16 AppUserModelID string valid for the call.
        if let Err(err) = unsafe { SetCurrentProcessExplicitAppUserModelID(PCWSTR(wide.as_ptr())) }
        {
            log::debug!("SetCurrentProcessExplicitAppUserModelID skipped: {err}");
        }
    }
}

/// Format an absolute filesystem path as a single safely quoted Win32 `CommandLineToArgvW`
/// argument, rejecting relative paths (flag injection) and control/NUL characters.
#[must_use]
pub fn escape_win32_jump_arg(path: &Path) -> Option<String> {
    if !path.is_absolute() {
        return None;
    }
    let raw = path.to_str()?;
    if raw.is_empty() || raw.len() > 4096 {
        return None;
    }
    if raw.bytes().any(|b| b < 0x20 || b == 0x7f) {
        return None;
    }
    let mut out = String::with_capacity(raw.len() + 4);
    out.push('"');
    let mut pending_slashes = 0usize;
    for ch in raw.chars() {
        if ch == '\\' {
            pending_slashes += 1;
        } else if ch == '"' {
            // Double every backslash preceding an embedded quote, then escape the quote.
            for _ in 0..(pending_slashes * 2 + 1) {
                out.push('\\');
            }
            out.push('"');
            pending_slashes = 0;
        } else {
            for _ in 0..pending_slashes {
                out.push('\\');
            }
            pending_slashes = 0;
            out.push(ch);
        }
    }
    // Double any trailing backslashes (e.g. `C:\` -> `"C:\\"`) so they never escape the closing `"`.
    for _ in 0..(pending_slashes * 2) {
        out.push('\\');
    }
    out.push('"');
    Some(out)
}

/// Publish native Windows 11 Taskbar Jump List categories (`Pinned` + `Frequent`) strictly on the
/// background COM STA `ShellWorker` thread. Skips redundant COM commits when content is unchanged.
pub fn sync_taskbar_jump_list(
    pinned_title: &str,
    pinned: &[JumpListEntry],
    frequent_title: &str,
    frequent: &[JumpListEntry],
) -> Result<(), ShellError> {
    let sig = build_signature(pinned_title, pinned, frequent_title, frequent);
    if LAST_JUMP_LIST_SIGNATURE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_deref()
        == Some(sig.as_str())
    {
        return Ok(());
    }

    #[cfg(windows)]
    {
        commit_jump_list_com(pinned_title, pinned, frequent_title, frequent)?;
    }

    *LAST_JUMP_LIST_SIGNATURE
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = Some(sig);
    Ok(())
}

fn build_signature(
    pinned_title: &str,
    pinned: &[JumpListEntry],
    frequent_title: &str,
    frequent: &[JumpListEntry],
) -> String {
    let mut s = format!("P:{pinned_title}|");
    for e in pinned.iter().take(MAX_JUMP_ITEMS_PER_CATEGORY) {
        s.push_str(&e.label);
        s.push('=');
        s.push_str(&e.path.to_string_lossy());
        s.push(';');
    }
    s.push_str("|F:");
    s.push_str(frequent_title);
    s.push('|');
    for e in frequent.iter().take(MAX_JUMP_ITEMS_PER_CATEGORY) {
        s.push_str(&e.label);
        s.push('=');
        s.push_str(&e.path.to_string_lossy());
        s.push(';');
    }
    s
}

#[cfg(windows)]
fn commit_jump_list_com(
    pinned_title: &str,
    pinned: &[JumpListEntry],
    frequent_title: &str,
    frequent: &[JumpListEntry],
) -> Result<(), ShellError> {
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
    use windows::Win32::UI::Shell::Common::IObjectArray;
    use windows::Win32::UI::Shell::{DestinationList, ICustomDestinationList};
    use windows::core::PCWSTR;

    let exe = std::env::current_exe()
        .map_err(|e| ShellError::Windows(format!("无法获取可执行文件路径: {e}")))?;
    let exe_w = to_utf16_nul(&exe.to_string_lossy());
    let app_id_w = to_utf16_nul(APP_USER_MODEL_ID);

    // SAFETY: Creates Windows Shell `DestinationList` on the COM STA worker thread.
    let list: ICustomDestinationList =
        unsafe { CoCreateInstance(&DestinationList, None, CLSCTX_INPROC_SERVER) }
            .map_err(|e| ShellError::Windows(format!("创建 Jump List 失败: {e}")))?;

    // SAFETY: Pins Jump List updates exclusively to `rs-explorer`'s own AppUserModelID.
    unsafe { list.SetAppID(PCWSTR(app_id_w.as_ptr())) }
        .map_err(|e| ShellError::Windows(format!("设置 Jump List AppID 失败: {e}")))?;

    if pinned.is_empty() && frequent.is_empty() {
        // SAFETY: Clears stale Jump List for our isolated AppUserModelID; tolerate `FILE_NOT_FOUND`
        // when no list existed yet, but propagate real COM errors so signature isn't falsely cached.
        if let Err(err) = unsafe { list.DeleteList(PCWSTR(app_id_w.as_ptr())) } {
            const HRESULT_FILE_NOT_FOUND: i32 = -2147024894; // 0x80070002
            if err.code().0 != HRESULT_FILE_NOT_FOUND {
                return Err(ShellError::Windows(format!("清空 Jump List 失败: {err}")));
            }
        }
        return Ok(());
    }

    let mut min_slots: u32 = 0;
    // SAFETY: Starts transactional Jump List update; `CommitGuard` aborts on any early return.
    let removed: IObjectArray = unsafe { list.BeginList(&mut min_slots) }
        .map_err(|e| ShellError::Windows(format!("BeginList 失败: {e}")))?;

    struct CommitGuard<'a> {
        list: &'a ICustomDestinationList,
        committed: bool,
    }
    impl Drop for CommitGuard<'_> {
        fn drop(&mut self) {
            if !self.committed {
                // SAFETY: Aborts uncommitted Jump List transaction on error.
                let _ = unsafe { self.list.AbortList() };
            }
        }
    }
    let mut guard = CommitGuard {
        list: &list,
        committed: false,
    };

    let removed_args = collect_removed_jump_args(&removed);
    append_category_if_nonempty(&list, pinned_title, pinned, &exe_w, &removed_args)?;
    append_category_if_nonempty(&list, frequent_title, frequent, &exe_w, &removed_args)?;

    // SAFETY: Commits the constructed Jump List categories atomically.
    unsafe { list.CommitList() }
        .map_err(|e| ShellError::Windows(format!("CommitList 失败: {e}")))?;
    guard.committed = true;
    Ok(())
}

#[cfg(windows)]
fn collect_removed_jump_args(
    removed: &windows::Win32::UI::Shell::Common::IObjectArray,
) -> std::collections::HashSet<String> {
    use windows::Win32::UI::Shell::IShellLinkW;

    let mut out = std::collections::HashSet::new();
    // SAFETY: Queries removed destination count on valid COM `IObjectArray`.
    let count = unsafe { removed.GetCount() }.unwrap_or(0);
    let mut buf = vec![0u16; 4096];
    for i in 0..count {
        // SAFETY: Reads removed `IShellLinkW` item at valid index `i < count`.
        if let Ok(link) = unsafe { removed.GetAt::<IShellLinkW>(i) } {
            // SAFETY: `buf` is a writable UTF-16 buffer for `IShellLinkW::GetArguments`.
            if unsafe { link.GetArguments(&mut buf) }.is_ok() {
                let nul = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
                if nul > 0 {
                    let arg = String::from_utf16_lossy(&buf[..nul]);
                    out.insert(arg.to_ascii_lowercase());
                }
            }
        }
    }
    out
}

#[cfg(windows)]
fn append_category_if_nonempty(
    list: &windows::Win32::UI::Shell::ICustomDestinationList,
    title: &str,
    entries: &[JumpListEntry],
    exe_w: &[u16],
    removed_args: &std::collections::HashSet<String>,
) -> Result<(), ShellError> {
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
    use windows::Win32::UI::Shell::Common::{IObjectArray, IObjectCollection};
    use windows::Win32::UI::Shell::EnumerableObjectCollection;
    use windows::core::{Interface, PCWSTR};

    if entries.is_empty() || title.trim().is_empty() {
        return Ok(());
    }
    // SAFETY: Creates Shell `EnumerableObjectCollection` on STA thread.
    let col: IObjectCollection =
        unsafe { CoCreateInstance(&EnumerableObjectCollection, None, CLSCTX_INPROC_SERVER) }
            .map_err(|e| ShellError::Windows(format!("创建 Jump List 集合失败: {e}")))?;

    let mut count = 0usize;
    for entry in entries.iter().take(MAX_JUMP_ITEMS_PER_CATEGORY) {
        if let Some(arg) = escape_win32_jump_arg(&entry.path)
            && removed_args.contains(&arg.to_ascii_lowercase())
        {
            continue;
        }
        if let Some(link) = build_shell_link(entry, exe_w) {
            // SAFETY: Adds valid `IShellLinkW` (`IUnknown`) into `IObjectCollection`.
            if unsafe { col.AddObject(&link) }.is_ok() {
                count += 1;
            }
        }
    }
    if count == 0 {
        return Ok(());
    }
    let arr: IObjectArray = col
        .cast()
        .map_err(|e| ShellError::Windows(format!("转换 IObjectArray 失败: {e}")))?;
    let title_w = to_utf16_nul(title);
    // SAFETY: Appends valid custom category with NUL-terminated title and `IObjectArray`.
    unsafe { list.AppendCategory(PCWSTR(title_w.as_ptr()), &arr) }
        .map_err(|e| ShellError::Windows(format!("AppendCategory({title}) 失败: {e}")))
}

#[cfg(windows)]
fn build_shell_link(
    entry: &JumpListEntry,
    exe_w: &[u16],
) -> Option<windows::Win32::UI::Shell::IShellLinkW> {
    use windows::Win32::Foundation::PROPERTYKEY;
    use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
    use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
    use windows::core::{GUID, Interface, PCWSTR};

    // Standard Windows `PKEY_Title` (`FMTID_SummaryInformation`, PID 2).
    const PKEY_TITLE: PROPERTYKEY = PROPERTYKEY {
        fmtid: GUID::from_u128(0xF29F_85E0_4FF9_1068_AB91_0800_2B27_B3D9),
        pid: 2,
    };

    let clean_label = entry.label.trim();
    if clean_label.is_empty() {
        return None;
    }
    let arg = escape_win32_jump_arg(&entry.path)?;
    let arg_w = to_utf16_nul(&arg);
    let label_w = to_utf16_nul(clean_label);

    // SAFETY: Creates `ShellLink` COM object on initialized STA thread.
    let link: IShellLinkW =
        unsafe { CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER) }.ok()?;
    // SAFETY: All wide buffers are NUL-terminated and live across their COM calls.
    unsafe {
        link.SetPath(PCWSTR(exe_w.as_ptr())).ok()?;
        link.SetArguments(PCWSTR(arg_w.as_ptr())).ok()?;
        link.SetDescription(PCWSTR(label_w.as_ptr())).ok()?;
    }

    let (icon_file, icon_idx) = resolve_icon_location(&entry.path);
    let icon_w = to_utf16_nul(&icon_file);
    // SAFETY: `icon_w` is NUL-terminated UTF-16 valid for `SetIconLocation`.
    let _ = unsafe { link.SetIconLocation(PCWSTR(icon_w.as_ptr()), icon_idx) };

    let store: IPropertyStore = link.cast().ok()?;
    let prop_val = PROPVARIANT::from(clean_label);
    // SAFETY: `PKEY_TITLE` and `prop_val` are valid for `SetValue` + `Commit`.
    unsafe {
        store.SetValue(&PKEY_TITLE, &prop_val).ok()?;
        store.Commit().ok()?;
    }
    Some(link)
}

#[cfg(windows)]
fn resolve_icon_location(path: &Path) -> (String, i32) {
    use windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES;
    use windows::Win32::UI::Shell::{SHFILEINFOW, SHGFI_ICONLOCATION, SHGetFileInfoW};
    use windows::core::PCWSTR;

    let raw = path.to_string_lossy();
    let imageres = rs_explorer_core::ipc::win_sec::windows_root_dir()
        .map(|w| w.join("System32").join("imageres.dll"))
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows\System32\imageres.dll"))
        .to_string_lossy()
        .into_owned();

    // Never probe remote UNC shares synchronously on the COM STA thread (blocks 20-45s & leaks NTLMv2).
    if raw.starts_with(r"\\") || raw.starts_with("//") {
        return (imageres, -3);
    }

    let path_w = to_utf16_nul(&raw);
    let mut info = SHFILEINFOW::default();
    // SAFETY: `path_w` is NUL-terminated UTF-16 and `info` has exact byte size.
    let ok = unsafe {
        SHGetFileInfoW(
            PCWSTR(path_w.as_ptr()),
            FILE_FLAGS_AND_ATTRIBUTES(0),
            Some(&mut info),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICONLOCATION,
        )
    };
    if ok != 0 {
        let nul = info
            .szDisplayName
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(info.szDisplayName.len());
        if nul > 0 {
            let loc = String::from_utf16_lossy(&info.szDisplayName[..nul]);
            if !loc.is_empty() {
                return (loc, info.iIcon);
            }
        }
    }

    let b = raw.as_bytes();
    let is_drive_root = b.len() == 3
        && b[0].is_ascii_alphabetic()
        && b[1] == b':'
        && (b[2] == b'\\' || b[2] == b'/');
    let fallback_idx = if is_drive_root { -30 } else { -3 };
    (imageres, fallback_idx)
}

#[cfg(windows)]
fn to_utf16_nul(s: &str) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    std::ffi::OsStr::new(s)
        .encode_wide()
        .chain(Some(0))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escape_win32_jump_arg_quotes_trailing_slashes_and_blocks_flag_injection() {
        // Drive root trailing `\` MUST become `\\` before closing quote so CommandLineToArgvW
        // decodes `C:\` instead of eating the closing quote!
        assert_eq!(
            escape_win32_jump_arg(Path::new(r"C:\")),
            Some(r#""C:\\""#.to_string())
        );
        assert_eq!(
            escape_win32_jump_arg(Path::new(r"D:\My Docs\Report")),
            Some(r#""D:\My Docs\Report""#.to_string())
        );
        assert_eq!(
            escape_win32_jump_arg(Path::new(r#"D:\Folder "A"\"#)),
            Some(r#""D:\Folder \"A\"\\""#.to_string())
        );
        // Relative CLI flag strings and control chars MUST be rejected fail-closed!
        assert_eq!(escape_win32_jump_arg(Path::new("--shellguard")), None);
        assert_eq!(escape_win32_jump_arg(Path::new("--new-window")), None);
        assert_eq!(escape_win32_jump_arg(Path::new("C:\\bad\npath")), None);
        assert_eq!(escape_win32_jump_arg(Path::new("C:\\bad\0path")), None);
    }
}

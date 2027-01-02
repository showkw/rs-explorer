use std::fs;
use std::path::{Path, PathBuf};

use rs_explorer_core::fs_win::validate_entry_name;

use crate::ShellError;

/// Clipboard file transfer semantics shared with Windows Explorer (`Preferred DropEffect`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipboardMode {
    Copy,
    Cut,
}

/// Create a new folder in `dir`, appending ` (2)`, ` (3)`, ... on collision like Windows Explorer.
pub fn create_folder(dir: &Path, base_name: &str) -> Result<PathBuf, ShellError> {
    validate_entry_name(base_name).map_err(|e| ShellError::Validation(e.to_string()))?;

    let mut candidate = dir.join(base_name);
    let mut suffix = 2u32;
    while candidate.exists() {
        candidate = dir.join(format!("{base_name} ({suffix})"));
        suffix = suffix.saturating_add(1);
    }

    fs::create_dir(&candidate)?;
    Ok(candidate)
}

/// Rename a file or folder safely after validating Windows filename rules.
pub fn rename_path(src: &Path, new_name: &str) -> Result<PathBuf, ShellError> {
    let trimmed = new_name.trim();
    validate_entry_name(trimmed).map_err(|e| ShellError::Validation(e.to_string()))?;

    let parent = src
        .parent()
        .ok_or_else(|| ShellError::Validation("无法重命名根目录".to_string()))?;
    let dst = parent.join(trimmed);

    if src == dst {
        return Ok(dst);
    }

    let case_only_change = src
        .file_name()
        .is_some_and(|old| old.to_string_lossy().eq_ignore_ascii_case(trimmed));
    if !case_only_change && dst.exists() {
        return Err(ShellError::Validation(format!(
            "目标名称 '{trimmed}' 已存在"
        )));
    }

    fs::rename(src, &dst)?;
    Ok(dst)
}

/// Open a file or directory using the system default handler (`ShellExecuteW`).
#[cfg(windows)]
pub fn open_path(hwnd_raw: isize, path: &Path) -> Result<(), ShellError> {
    use std::ffi::c_void;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    use windows::core::{PCWSTR, w};

    let path_w = to_utf16_nul(path);
    let hwnd = HWND(hwnd_raw as *mut c_void);

    // SAFETY: `path_w` is NUL-terminated UTF-16 and lives across `ShellExecuteW`.
    let res = unsafe {
        ShellExecuteW(
            Some(hwnd),
            w!("open"),
            PCWSTR(path_w.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };

    if (res.0 as isize) <= 32 {
        return Err(ShellError::Windows(format!(
            "无法打开 '{}' (code={})",
            path.display(),
            res.0 as isize
        )));
    }
    Ok(())
}

/// Open a URL (`https://...`), Windows URI (`shell:...`, `ms-settings:...`), or command/applet
/// via `ShellExecuteW` with an optional working directory (matching native Explorer address bar).
#[cfg(windows)]
pub fn open_target(
    hwnd_raw: isize,
    target: &str,
    work_dir: Option<&Path>,
) -> Result<(), ShellError> {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    use windows::core::{PCWSTR, w};

    let target_w: Vec<u16> = std::ffi::OsStr::new(target)
        .encode_wide()
        .chain(Some(0))
        .collect();
    let dir_w: Option<Vec<u16>> = work_dir.map(to_utf16_nul);
    let dir_ptr = dir_w
        .as_ref()
        .map_or(PCWSTR::null(), |v| PCWSTR(v.as_ptr()));
    let hwnd = HWND(hwnd_raw as *mut c_void);

    // SAFETY: `target_w` and optional `dir_w` are NUL-terminated UTF-16 buffers valid across call.
    let res = unsafe {
        ShellExecuteW(
            Some(hwnd),
            w!("open"),
            PCWSTR(target_w.as_ptr()),
            PCWSTR::null(),
            dir_ptr,
            SW_SHOWNORMAL,
        )
    };
    if (res.0 as isize) <= 32 {
        return Err(ShellError::Windows(format!(
            "无法打开 '{target}' (code={})",
            res.0 as isize
        )));
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn open_target(
    _hwnd: isize,
    _target: &str,
    _work_dir: Option<&Path>,
) -> Result<(), ShellError> {
    Err(ShellError::Unsupported)
}

#[cfg(not(windows))]
pub fn open_path(_hwnd_raw: isize, _path: &Path) -> Result<(), ShellError> {
    Ok(())
}

/// Open the native Windows Properties dialog for `path`.
#[cfg(windows)]
pub fn show_properties(hwnd_raw: isize, path: &Path) -> Result<(), ShellError> {
    use std::ffi::c_void;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::Shell::{SEE_MASK_INVOKEIDLIST, SHELLEXECUTEINFOW, ShellExecuteExW};
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    use windows::core::{PCWSTR, w};

    let path_w = to_utf16_nul(path);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_INVOKEIDLIST,
        hwnd: HWND(hwnd_raw as *mut c_void),
        lpVerb: w!("properties"),
        lpFile: PCWSTR(path_w.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };

    // SAFETY: `info` and `path_w` remain valid for the duration of `ShellExecuteExW`.
    unsafe { ShellExecuteExW(&mut info) }
        .map_err(|e| ShellError::Windows(format!("打开属性窗口失败: {e}")))
}

#[cfg(not(windows))]
pub fn show_properties(_hwnd_raw: isize, _path: &Path) -> Result<(), ShellError> {
    Ok(())
}

/// Open Windows Terminal (falling back to PowerShell) rooted in `dir`.
pub fn open_in_terminal(dir: &Path) -> Result<(), ShellError> {
    if std::process::Command::new("wt.exe")
        .arg("-d")
        .arg(dir)
        .spawn()
        .is_ok()
    {
        return Ok(());
    }

    std::process::Command::new("powershell.exe")
        .arg("-NoExit")
        .arg("-Command")
        .arg(format!(
            "Set-Location -LiteralPath '{}'",
            dir.to_string_lossy().replace('\'', "''")
        ))
        .spawn()
        .map_err(|e| ShellError::Windows(format!("启动终端失败: {e}")))?;
    Ok(())
}

/// Result of a Windows Shell file operation distinguishing full completion from user abort.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileOpOutcome {
    Completed(usize),
    Aborted,
}

/// Delete paths to the Windows Recycle Bin (or permanently when `permanent == true`).
pub fn delete_paths(
    hwnd_raw: isize,
    paths: &[PathBuf],
    permanent: bool,
) -> Result<FileOpOutcome, ShellError> {
    delete_paths_with_ui(hwnd_raw, paths, permanent, true)
}

/// Low-level Win32 `SHFileOperationW(FO_DELETE)` wrapper allowing non-interactive E2E tests
/// to verify real Win32 deletion without spawning modal confirmation dialogs or littering
/// the user's Recycle Bin.
#[cfg(windows)]
pub fn delete_paths_with_ui(
    hwnd_raw: isize,
    paths: &[PathBuf],
    permanent: bool,
    interactive: bool,
) -> Result<FileOpOutcome, ShellError> {
    use std::ffi::c_void;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::Shell::{
        FO_DELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT,
        FOF_WANTNUKEWARNING, SHFILEOPSTRUCTW, SHFileOperationW,
    };
    use windows::core::PCWSTR;

    if paths.is_empty() {
        return Ok(FileOpOutcome::Completed(0));
    }

    let from_buf = build_double_nul_paths(paths);
    let flags = if permanent {
        if interactive {
            FOF_WANTNUKEWARNING
        } else {
            FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI
        }
    } else if interactive {
        FOF_ALLOWUNDO | FOF_NOCONFIRMATION
    } else {
        FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI
    };

    let mut op = SHFILEOPSTRUCTW {
        hwnd: HWND(hwnd_raw as *mut c_void),
        wFunc: FO_DELETE,
        pFrom: PCWSTR(from_buf.as_ptr()),
        pTo: PCWSTR::null(),
        fFlags: flags.0 as u16,
        ..Default::default()
    };

    // SAFETY: `from_buf` is double-NUL-terminated UTF-16 and lives across `SHFileOperationW`.
    let rc = unsafe { SHFileOperationW(&mut op) };
    if op.fAnyOperationsAborted.as_bool() {
        return Ok(FileOpOutcome::Aborted);
    }
    if rc != 0 {
        return Err(ShellError::Windows(format!(
            "删除操作失败 (SHFileOperationW code={rc})"
        )));
    }
    Ok(FileOpOutcome::Completed(paths.len()))
}

#[cfg(not(windows))]
pub fn delete_paths_with_ui(
    _hwnd_raw: isize,
    paths: &[PathBuf],
    _permanent: bool,
    _interactive: bool,
) -> Result<FileOpOutcome, ShellError> {
    for p in paths {
        if p.is_dir() {
            fs::remove_dir_all(p)?;
        } else {
            fs::remove_file(p)?;
        }
    }
    Ok(FileOpOutcome::Completed(paths.len()))
}

/// Write paths to the native Windows clipboard (`CF_HDROP` + `Preferred DropEffect`) so
/// Copy/Cut seamlessly interoperates with Windows Explorer and all desktop apps.
#[cfg(windows)]
pub fn write_clipboard_files(
    hwnd_raw: isize,
    paths: &[PathBuf],
    mode: ClipboardMode,
) -> Result<(), ShellError> {
    use std::ffi::c_void;
    use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND, POINT};
    use windows::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
    };
    use windows::Win32::System::Memory::{
        GMEM_MOVEABLE, GMEM_ZEROINIT, GlobalAlloc, GlobalLock, GlobalUnlock,
    };
    use windows::Win32::System::Ole::CF_HDROP;
    use windows::Win32::UI::Shell::DROPFILES;
    use windows::core::{BOOL, w};

    if paths.is_empty() {
        return Ok(());
    }

    struct ClipboardGuard;
    impl Drop for ClipboardGuard {
        fn drop(&mut self) {
            // SAFETY: Matches a successful `OpenClipboard` on the current thread.
            let _ = unsafe { CloseClipboard() };
        }
    }

    let hwnd = HWND(hwnd_raw as *mut c_void);
    // SAFETY: Standard Win32 clipboard ownership acquisition.
    unsafe { OpenClipboard(Some(hwnd)) }
        .map_err(|e| ShellError::Windows(format!("无法打开系统剪贴板: {e}")))?;
    let _clip_guard = ClipboardGuard;

    // SAFETY: Clipboard is open by this thread.
    unsafe { EmptyClipboard() }
        .map_err(|e| ShellError::Windows(format!("清空系统剪贴板失败: {e}")))?;

    // 1. Allocate and populate CF_HDROP payload (DROPFILES header + UTF-16 double-NUL list).
    let list_w = build_double_nul_paths(paths);
    let header_len = std::mem::size_of::<DROPFILES>();
    let total_bytes = header_len + list_w.len() * std::mem::size_of::<u16>();

    // SAFETY: `GlobalAlloc` allocates movable zeroed memory for clipboard handoff.
    let hdrop_mem: HGLOBAL = unsafe { GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, total_bytes) }
        .map_err(|e| ShellError::Windows(format!("分配剪贴板内存失败: {e}")))?;

    // SAFETY: `hdrop_mem` is valid movable memory of `total_bytes`.
    let raw_ptr = unsafe { GlobalLock(hdrop_mem) };
    if raw_ptr.is_null() {
        // SAFETY: Free unhanded allocation on lock failure.
        let _ = unsafe { GlobalFree(Some(hdrop_mem)) };
        return Err(ShellError::Windows("锁定剪贴板内存失败".to_string()));
    }

    let header = DROPFILES {
        pFiles: header_len as u32,
        pt: POINT { x: 0, y: 0 },
        fNC: BOOL(0),
        fWide: BOOL(1),
    };
    // SAFETY: `raw_ptr` points to at least `header_len + list_w.len()*2` writable bytes.
    unsafe {
        std::ptr::write(raw_ptr.cast::<DROPFILES>(), header);
        let text_dst = raw_ptr.cast::<u8>().add(header_len).cast::<u16>();
        std::ptr::copy_nonoverlapping(list_w.as_ptr(), text_dst, list_w.len());
        let _ = GlobalUnlock(hdrop_mem);
    }

    // SAFETY: On success, Windows takes ownership of `hdrop_mem`; on failure we free it.
    if let Err(e) = unsafe { SetClipboardData(u32::from(CF_HDROP.0), Some(HANDLE(hdrop_mem.0))) } {
        // SAFETY: Clipboard did not assume ownership after error.
        let _ = unsafe { GlobalFree(Some(hdrop_mem)) };
        return Err(ShellError::Windows(format!("写入 CF_HDROP 失败: {e}")));
    }

    // 2. Write `Preferred DropEffect` so Explorer knows Copy (1) vs Cut/Move (2).
    // SAFETY: Static UTF-16 clipboard format name.
    let drop_effect_fmt = unsafe { RegisterClipboardFormatW(w!("Preferred DropEffect")) };
    if drop_effect_fmt != 0 {
        let effect_val: u32 = match mode {
            ClipboardMode::Copy => 1,
            ClipboardMode::Cut => 2,
        };
        // SAFETY: Allocates 4 bytes for DWORD drop effect.
        if let Ok(heffect) = unsafe { GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, 4) } {
            // SAFETY: Locking freshly allocated 4-byte block.
            let ptr = unsafe { GlobalLock(heffect) };
            if !ptr.is_null() {
                // SAFETY: `ptr` holds 4 writable bytes.
                unsafe {
                    std::ptr::write(ptr.cast::<u32>(), effect_val);
                    let _ = GlobalUnlock(heffect);
                }
                // SAFETY: Handoff to system clipboard; free on error.
                if unsafe { SetClipboardData(drop_effect_fmt, Some(HANDLE(heffect.0))) }.is_err() {
                    // SAFETY: Free allocation not accepted by clipboard.
                    let _ = unsafe { GlobalFree(Some(heffect)) };
                }
            } else {
                // SAFETY: Free allocation on lock failure.
                let _ = unsafe { GlobalFree(Some(heffect)) };
            }
        }
    }

    Ok(())
}

#[cfg(not(windows))]
pub fn write_clipboard_files(
    _hwnd_raw: isize,
    _paths: &[PathBuf],
    _mode: ClipboardMode,
) -> Result<(), ShellError> {
    Ok(())
}

/// Read file list and Copy/Cut mode (`CF_HDROP` + `Preferred DropEffect`) from the Windows
/// clipboard without performing the filesystem transfer yet (used by the async transfer engine).
#[cfg(windows)]
pub fn read_clipboard_files(hwnd_raw: isize) -> Result<(Vec<PathBuf>, ClipboardMode), ShellError> {
    use std::ffi::c_void;
    use windows::Win32::Foundation::{HGLOBAL, HWND};
    use windows::Win32::System::DataExchange::{
        CloseClipboard, GetClipboardData, OpenClipboard, RegisterClipboardFormatW,
    };
    use windows::Win32::System::Memory::{GlobalLock, GlobalUnlock};
    use windows::Win32::System::Ole::CF_HDROP;
    use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};
    use windows::core::w;

    struct ClipboardGuard;
    impl Drop for ClipboardGuard {
        fn drop(&mut self) {
            // SAFETY: Matches successful `OpenClipboard` on this thread.
            let _ = unsafe { CloseClipboard() };
        }
    }

    let hwnd = HWND(hwnd_raw as *mut c_void);
    // SAFETY: Acquire clipboard read access.
    unsafe { OpenClipboard(Some(hwnd)) }
        .map_err(|e| ShellError::Windows(format!("无法读取系统剪贴板: {e}")))?;
    let _guard = ClipboardGuard;

    // SAFETY: Clipboard is open; `GetClipboardData` returns a system-owned handle.
    let Ok(hdrop_handle) = (unsafe { GetClipboardData(u32::from(CF_HDROP.0)) }) else {
        return Ok((Vec::new(), ClipboardMode::Copy));
    };
    let hdrop = HDROP(hdrop_handle.0);

    // SAFETY: Query number of dropped file entries with index `0xFFFF_FFFF`.
    let count = unsafe { DragQueryFileW(hdrop, 0xFFFF_FFFF, None) };
    let mut files = Vec::with_capacity(count as usize);
    for idx in 0..count {
        // SAFETY: Query required UTF-16 length for entry `idx`.
        let len = unsafe { DragQueryFileW(hdrop, idx, None) };
        if len == 0 {
            continue;
        }
        let mut buf = vec![0u16; (len + 1) as usize];
        // SAFETY: `buf` has space for `len + 1` UTF-16 code units.
        let copied = unsafe { DragQueryFileW(hdrop, idx, Some(&mut buf)) };
        if copied > 0 {
            files.push(PathBuf::from(String::from_utf16_lossy(
                &buf[..copied as usize],
            )));
        }
    }

    let mut clip_mode = ClipboardMode::Copy;
    // SAFETY: Query optional `Preferred DropEffect` DWORD.
    let drop_effect_fmt = unsafe { RegisterClipboardFormatW(w!("Preferred DropEffect")) };
    if drop_effect_fmt != 0 {
        // SAFETY: Clipboard is open by this thread; returns a system-owned handle if present.
        if let Ok(effect_handle) = unsafe { GetClipboardData(drop_effect_fmt) } {
            let hglobal = HGLOBAL(effect_handle.0);
            // SAFETY: Lock clipboard DWORD memory while clipboard remains open.
            let ptr = unsafe { GlobalLock(hglobal) };
            if !ptr.is_null() {
                // SAFETY: `Preferred DropEffect` stores a 4-byte `u32`.
                let effect = unsafe { *ptr.cast::<u32>() };
                // SAFETY: Match `GlobalLock`.
                let _ = unsafe { GlobalUnlock(hglobal) };
                if (effect & 2) != 0 {
                    clip_mode = ClipboardMode::Cut;
                }
            }
        }
    }

    Ok((files, clip_mode))
}

#[cfg(not(windows))]
pub fn read_clipboard_files(_hwnd_raw: isize) -> Result<(Vec<PathBuf>, ClipboardMode), ShellError> {
    Ok((Vec::new(), ClipboardMode::Copy))
}

/// Paste files from the Windows system clipboard (`CF_HDROP`) into `target_dir`.
#[cfg(windows)]
pub fn paste_clipboard_files(
    hwnd_raw: isize,
    target_dir: &Path,
) -> Result<FileOpOutcome, ShellError> {
    use std::ffi::c_void;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::Shell::{
        FO_COPY, FO_MOVE, FOF_ALLOWUNDO, FOF_RENAMEONCOLLISION, SHFILEOPSTRUCTW, SHFileOperationW,
    };
    use windows::core::PCWSTR;

    let (sources, mode) = read_clipboard_files(hwnd_raw)?;
    if sources.is_empty() {
        return Ok(FileOpOutcome::Completed(0));
    }

    let from_buf = build_double_nul_paths(&sources);
    let to_buf = build_double_nul_paths(&[target_dir.to_path_buf()]);
    let func = match mode {
        ClipboardMode::Copy => FO_COPY,
        ClipboardMode::Cut => FO_MOVE,
    };

    let mut op = SHFILEOPSTRUCTW {
        hwnd: HWND(hwnd_raw as *mut c_void),
        wFunc: func,
        pFrom: PCWSTR(from_buf.as_ptr()),
        pTo: PCWSTR(to_buf.as_ptr()),
        fFlags: (FOF_ALLOWUNDO | FOF_RENAMEONCOLLISION).0 as u16,
        ..Default::default()
    };

    // SAFETY: Both `from_buf` and `to_buf` are double-NUL UTF-16 lists alive across the call.
    let rc = unsafe { SHFileOperationW(&mut op) };
    if op.fAnyOperationsAborted.as_bool() {
        return Ok(FileOpOutcome::Aborted);
    }
    if rc != 0 {
        return Err(ShellError::Windows(format!(
            "粘贴文件失败 (SHFileOperationW code={rc})"
        )));
    }
    Ok(FileOpOutcome::Completed(sources.len()))
}

#[cfg(not(windows))]
pub fn paste_clipboard_files(
    _hwnd_raw: isize,
    _target_dir: &Path,
) -> Result<FileOpOutcome, ShellError> {
    Ok(FileOpOutcome::Completed(0))
}

#[cfg(windows)]
pub(crate) fn to_utf16_nul(path: &Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    path.as_os_str().encode_wide().chain(Some(0)).collect()
}

#[cfg(windows)]
fn build_double_nul_paths(paths: &[PathBuf]) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    let mut out = Vec::new();
    for p in paths {
        out.extend(p.as_os_str().encode_wide());
        out.push(0);
    }
    out.push(0);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn create_folder_resolves_collisions_and_rename_validates() {
        let dir = tempdir().expect("tempdir");
        let first = create_folder(dir.path(), "新建文件夹").expect("create first");
        let second = create_folder(dir.path(), "新建文件夹").expect("create second");
        let third = create_folder(dir.path(), "新建文件夹").expect("create third");
        assert!(first.ends_with("新建文件夹"));
        assert!(second.ends_with("新建文件夹 (2)"));
        assert!(third.ends_with("新建文件夹 (3)"));

        let renamed = rename_path(&second, "文档归档").expect("rename");
        assert!(renamed.exists());
        assert!(rename_path(&renamed, "CON").is_err());
        // Duplicate non-case-only target must be rejected cleanly.
        assert!(rename_path(&third, "文档归档").is_err());

        // Case-only rename on Windows NTFS must succeed cleanly.
        let alpha = create_folder(dir.path(), "Alpha").expect("create alpha");
        let renamed_case = rename_path(&alpha, "alpha").expect("case-only rename");
        assert!(renamed_case.exists());
    }
}

mod clipboard;

use std::fs;
use std::path::{Path, PathBuf};

use rs_explorer_core::fs_win::validate_entry_name;

use crate::ShellError;

pub use clipboard::{
    ClipboardClearOutcome, ClipboardMode, CutClipboardClaimToken, claim_cut_clipboard_seq,
    claim_cut_clipboard_seq_with_job_token, clear_clipboard_if_seq_matches, clipboard_has_files,
    clipboard_sequence_number, is_cut_clipboard_seq_claimed, paste_clipboard_files,
    paste_clipboard_files_if_matches, read_clipboard_files, read_clipboard_files_with_seq,
    reconcile_cut_clipboard, release_cut_clipboard_seq, write_clipboard_files,
    write_clipboard_files_checked,
};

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
    let safe_default_dir = if work_dir.is_none() {
        rs_explorer_core::ipc::win_sec::windows_root_dir()
    } else {
        None
    };
    let dir_w: Option<Vec<u16>> = work_dir
        .map(to_utf16_nul)
        .or_else(|| safe_default_dir.as_deref().map(to_utf16_nul));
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

pub use crate::worker::terminal::{
    TerminalLaunchPlan, build_terminal_launch_plan, open_in_terminal, resolve_system32_exe,
    resolve_windows_applet_path,
};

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

#[cfg(windows)]
pub(crate) fn to_utf16_nul(path: &Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    path.as_os_str().encode_wide().chain(Some(0)).collect()
}

#[cfg(windows)]
pub(crate) fn build_double_nul_paths(paths: &[PathBuf]) -> Vec<u16> {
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

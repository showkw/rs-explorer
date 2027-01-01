use std::path::PathBuf;

use crate::ShellError;

/// Display the native Windows Explorer Shell context menu (`IContextMenu`) for `paths`
/// at screen coordinates `(screen_x, screen_y)` and execute any selected command.
///
/// Always invoked on the dedicated COM STA worker thread so slow third-party shell extensions
/// never freeze the GPUI render loop.
#[cfg(windows)]
pub fn show_native_context_menu(
    hwnd_raw: isize,
    paths: &[PathBuf],
    screen_x: i32,
    screen_y: i32,
) -> Result<bool, ShellError> {
    use std::ffi::c_void;
    use windows::Win32::Foundation::{HWND, POINT};
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::Common::ITEMIDLIST;
    use windows::Win32::UI::Shell::{
        CMF_EXPLORE, CMF_NORMAL, CMINVOKECOMMANDINFO, IContextMenu, IShellFolder, SHBindToParent,
        SHParseDisplayName,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CreatePopupMenu, DestroyMenu, GetCursorPos, HMENU, SW_SHOWNORMAL, TPM_LEFTALIGN,
        TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenuEx,
    };
    use windows::core::{PCSTR, PCWSTR};

    use crate::ops::to_utf16_nul;

    if paths.is_empty() {
        return Ok(false);
    }

    struct PidlGuard(*mut ITEMIDLIST);
    impl Drop for PidlGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: Allocated by `SHParseDisplayName`, freed once via `CoTaskMemFree`.
                unsafe { CoTaskMemFree(Some(self.0.cast::<c_void>())) };
            }
        }
    }

    struct MenuGuard(HMENU);
    impl Drop for MenuGuard {
        fn drop(&mut self) {
            if !self.0.is_invalid() {
                // SAFETY: Valid menu handle returned by `CreatePopupMenu`.
                let _ = unsafe { DestroyMenu(self.0) };
            }
        }
    }

    let mut pidl_guards = Vec::with_capacity(paths.len());
    let mut child_pidls: Vec<*const ITEMIDLIST> = Vec::with_capacity(paths.len());
    let mut parent_folder: Option<IShellFolder> = None;

    for path in paths {
        let path_w = to_utf16_nul(path);
        let mut abs_pidl: *mut ITEMIDLIST = std::ptr::null_mut();
        // SAFETY: `path_w` is NUL-terminated UTF-16; `abs_pidl` receives an owned PIDL.
        unsafe { SHParseDisplayName(PCWSTR(path_w.as_ptr()), None, &mut abs_pidl, 0, None) }
            .map_err(|e| ShellError::Windows(format!("解析 Shell 路径失败: {e}")))?;

        let guard = PidlGuard(abs_pidl);
        let mut rel_pidl: *mut ITEMIDLIST = std::ptr::null_mut();
        // SAFETY: `guard.0` is a valid PIDL; `rel_pidl` points inside `guard.0` so it stays valid
        // while `pidl_guards` is alive.
        let folder: IShellFolder = unsafe { SHBindToParent(guard.0, Some(&mut rel_pidl)) }
            .map_err(|e| ShellError::Windows(format!("绑定父级 ShellFolder 失败: {e}")))?;

        if parent_folder.is_none() {
            parent_folder = Some(folder);
        }
        child_pidls.push(rel_pidl.cast_const());
        pidl_guards.push(guard);
    }

    let Some(folder) = parent_folder else {
        return Ok(false);
    };

    let hwnd = HWND(hwnd_raw as *mut c_void);
    // SAFETY: `child_pidls` entries borrow from `pidl_guards`, which outlives `GetUIObjectOf`.
    let context_menu: IContextMenu = unsafe { folder.GetUIObjectOf(hwnd, &child_pidls, None) }
        .map_err(|e| ShellError::Windows(format!("获取原生右键菜单接口失败: {e}")))?;

    // SAFETY: Creates a fresh popup menu owned by `MenuGuard`.
    let hmenu = unsafe { CreatePopupMenu() }
        .map_err(|e| ShellError::Windows(format!("创建右键菜单失败: {e}")))?;
    let _menu_guard = MenuGuard(hmenu);

    const ID_CMD_FIRST: u32 = 1;
    const ID_CMD_LAST: u32 = 0x7FFF;

    // SAFETY: Populates `hmenu` with Shell extension items.
    unsafe {
        context_menu.QueryContextMenu(
            hmenu,
            0,
            ID_CMD_FIRST,
            ID_CMD_LAST,
            CMF_NORMAL | CMF_EXPLORE,
        )
    }
    .ok()
    .map_err(|e| ShellError::Windows(format!("填充原生右键菜单项失败: {e}")))?;

    let (x, y) = if screen_x == 0 && screen_y == 0 {
        let mut pt = POINT::default();
        // SAFETY: `pt` is valid stack storage.
        let _ = unsafe { GetCursorPos(&mut pt) };
        (pt.x, pt.y)
    } else {
        (screen_x, screen_y)
    };

    // SAFETY: `hmenu` is valid and `hwnd` is the owner window handle.
    let selected = unsafe {
        TrackPopupMenuEx(
            hmenu,
            (TPM_LEFTALIGN | TPM_RIGHTBUTTON | TPM_RETURNCMD).0,
            x,
            y,
            hwnd,
            None,
        )
    };

    let cmd_id = selected.0 as u32;
    if cmd_id < ID_CMD_FIRST {
        return Ok(false);
    }

    let invoke = CMINVOKECOMMANDINFO {
        cbSize: std::mem::size_of::<CMINVOKECOMMANDINFO>() as u32,
        hwnd,
        lpVerb: PCSTR((cmd_id - ID_CMD_FIRST) as usize as *const u8),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };

    // SAFETY: `invoke` is valid and carries the integer command offset selected by the user.
    unsafe { context_menu.InvokeCommand(&invoke) }
        .map_err(|e| ShellError::Windows(format!("执行右键菜单命令失败: {e}")))?;

    Ok(true)
}

#[cfg(not(windows))]
pub fn show_native_context_menu(
    _hwnd_raw: isize,
    _paths: &[PathBuf],
    _screen_x: i32,
    _screen_y: i32,
) -> Result<bool, ShellError> {
    Ok(false)
}

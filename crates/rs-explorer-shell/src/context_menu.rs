use std::path::PathBuf;

use crate::ShellError;

/// Display the classic native Windows Explorer Shell context menu (`IContextMenu`) for `paths`
/// using an **STA-thread-owned hidden popup host window**.
///
/// Passing the GPUI main-thread `HWND` directly to `TrackPopupMenuEx` from a background thread
/// causes Win32 cross-thread input-queue deadlock or silent menu failure; creating a short-lived
/// hidden host window on this STA thread avoids all cross-thread blocking and crashes.
#[cfg(windows)]
pub fn show_native_context_menu(
    _owner_hwnd_raw: isize,
    paths: &[PathBuf],
    screen_x: i32,
    screen_y: i32,
) -> Result<bool, ShellError> {
    use std::ffi::c_void;
    use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::Common::ITEMIDLIST;
    use windows::Win32::UI::Shell::{
        CMF_EXPLORE, CMF_NORMAL, CMINVOKECOMMANDINFO, IContextMenu, IShellFolder, SHBindToParent,
        SHParseDisplayName,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CreatePopupMenu, CreateWindowExW, DestroyMenu, DestroyWindow, GetCursorPos, HMENU,
        PostMessageW, SW_SHOWNORMAL, SetForegroundWindow, TPM_LEFTALIGN, TPM_RETURNCMD,
        TPM_RIGHTBUTTON, TrackPopupMenuEx, WM_NULL, WS_EX_TOOLWINDOW, WS_POPUP,
    };
    use windows::core::{PCSTR, PCWSTR, w};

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

    struct HostWindowGuard(HWND);
    impl Drop for HostWindowGuard {
        fn drop(&mut self) {
            if !self.0.is_invalid() {
                // SAFETY: Destroys temporary hidden host window created on this STA thread.
                let _ = unsafe { DestroyWindow(self.0) };
            }
        }
    }

    let (x, y) = if screen_x == 0 && screen_y == 0 {
        let mut pt = POINT::default();
        // SAFETY: `pt` is valid stack storage.
        let _ = unsafe { GetCursorPos(&mut pt) };
        (pt.x, pt.y)
    } else {
        (screen_x, screen_y)
    };

    // Create an STA-owned invisible popup host window so `TrackPopupMenuEx` runs its modal loop
    // cleanly on this thread without deadlocking the GPUI main window thread.
    // SAFETY: Standard Win32 built-in `"STATIC"` class popup window owned by current STA thread.
    let host_hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW,
            w!("STATIC"),
            w!(""),
            WS_POPUP,
            x,
            y,
            0,
            0,
            None,
            None,
            None,
            None,
        )
    }
    .map_err(|e| ShellError::Windows(format!("创建右键宿主窗口失败: {e}")))?;
    let _host_guard = HostWindowGuard(host_hwnd);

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
        // SAFETY: `guard.0` is valid and outlives `child_pidls` borrowing `rel_pidl`.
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

    // SAFETY: `child_pidls` borrow from `pidl_guards`, which stays alive past `GetUIObjectOf`.
    let context_menu: IContextMenu = unsafe { folder.GetUIObjectOf(host_hwnd, &child_pidls, None) }
        .map_err(|e| ShellError::Windows(format!("获取原生右键菜单接口失败: {e}")))?;

    // SAFETY: Fresh popup menu owned by `MenuGuard`.
    let hmenu = unsafe { CreatePopupMenu() }
        .map_err(|e| ShellError::Windows(format!("创建右键菜单失败: {e}")))?;
    let _menu_guard = MenuGuard(hmenu);

    const ID_CMD_FIRST: u32 = 1;
    const ID_CMD_LAST: u32 = 0x7FFF;

    // SAFETY: Populate `hmenu` with registered Windows Shell context menu extensions.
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

    // Required by Win32 docs so clicking outside dismisses the popup menu immediately.
    // SAFETY: `host_hwnd` is valid and owned by this STA thread.
    let _ = unsafe { SetForegroundWindow(host_hwnd) };

    // SAFETY: `hmenu` and `host_hwnd` both belong to this STA thread.
    let selected = unsafe {
        TrackPopupMenuEx(
            hmenu,
            (TPM_LEFTALIGN | TPM_RIGHTBUTTON | TPM_RETURNCMD).0,
            x,
            y,
            host_hwnd,
            None,
        )
    };

    // Required by Win32 docs to force clean task switch / dismissal after `TrackPopupMenuEx`.
    // SAFETY: `host_hwnd` is still alive.
    let _ = unsafe { PostMessageW(Some(host_hwnd), WM_NULL, WPARAM(0), LPARAM(0)) };

    let cmd_id = selected.0 as u32;
    if cmd_id < ID_CMD_FIRST {
        return Ok(false);
    }

    let invoke = CMINVOKECOMMANDINFO {
        cbSize: std::mem::size_of::<CMINVOKECOMMANDINFO>() as u32,
        hwnd: host_hwnd,
        lpVerb: PCSTR((cmd_id - ID_CMD_FIRST) as usize as *const u8),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };

    // SAFETY: `invoke` carries the command offset returned by `TrackPopupMenuEx`.
    unsafe { context_menu.InvokeCommand(&invoke) }
        .map_err(|e| ShellError::Windows(format!("执行右键菜单命令失败: {e}")))?;

    Ok(true)
}

#[cfg(not(windows))]
pub fn show_native_context_menu(
    _owner_hwnd_raw: isize,
    _paths: &[PathBuf],
    _screen_x: i32,
    _screen_y: i32,
) -> Result<bool, ShellError> {
    Ok(false)
}

use std::path::PathBuf;

use crate::ShellError;
use crate::icon::IconPixels;

/// Single parsed entry from Windows Shell `IContextMenu` ready for GPUI Fluent rendering.
#[derive(Debug, Clone)]
pub struct NativeMenuItem {
    /// Command ID offset passed back to `IContextMenu::InvokeCommand` (`None` for submenus/separators).
    pub cmd_id: Option<u32>,
    pub label: String,
    pub is_separator: bool,
    pub disabled: bool,
    pub icon: Option<IconPixels>,
    pub children: Vec<NativeMenuItem>,
}

/// Live STA-thread-owned Windows Shell `IContextMenu` session kept alive while the GPUI
/// "Show more options" menu is open, then dropped cleanly on invoke or dismissal.
#[cfg(windows)]
pub struct NativeMenuSession {
    context_menu: windows::Win32::UI::Shell::IContextMenu,
    hmenu: windows::Win32::UI::WindowsAndMessaging::HMENU,
    host_hwnd: windows::Win32::Foundation::HWND,
    pub refresh_dir: PathBuf,
}

#[cfg(not(windows))]
pub struct NativeMenuSession {
    pub refresh_dir: PathBuf,
}

#[cfg(windows)]
impl Drop for NativeMenuSession {
    fn drop(&mut self) {
        use windows::Win32::UI::WindowsAndMessaging::{DestroyMenu, DestroyWindow};
        if !self.hmenu.is_invalid() {
            // SAFETY: Valid `HMENU` created by `CreatePopupMenu` for this session.
            let _ = unsafe { DestroyMenu(self.hmenu) };
        }
        if !self.host_hwnd.is_invalid() {
            // SAFETY: Temporary hidden STA window created for this session.
            let _ = unsafe { DestroyWindow(self.host_hwnd) };
        }
    }
}

#[cfg(windows)]
const ID_CMD_FIRST: u32 = 1;
#[cfg(windows)]
const ID_CMD_LAST: u32 = 0x7FFF;

/// Prepare a native Windows Shell `IContextMenu` session on the STA thread and extract all
/// menu items, nested submenus (e.g. `7-Zip`, `Send To`), and icons for GPUI rendering.
///
/// - When `is_background` is `true`, binds `paths[0]` as an `IShellFolder` and queries
///   `CreateViewObject<IContextMenu>` so empty-space right-clicks yield the true Windows
///   directory background menu (never operating on the folder itself).
/// - When `is_background` is `false`, validates that all selected paths share the same parent
///   directory so cross-directory search multi-selections never pass mismatched relative PIDLs.
#[cfg(windows)]
pub fn prepare_native_menu_session(
    paths: &[PathBuf],
    is_background: bool,
    refresh_dir: PathBuf,
) -> Result<(NativeMenuSession, Vec<NativeMenuItem>), ShellError> {
    use std::ffi::c_void;
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::Common::ITEMIDLIST;
    use windows::Win32::UI::Shell::{
        CMF_EXPLORE, CMF_NORMAL, IContextMenu, IContextMenu2, IShellFolder, SHBindToObject,
        SHBindToParent, SHParseDisplayName,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CreatePopupMenu, CreateWindowExW, DestroyMenu, DestroyWindow, WS_EX_TOOLWINDOW, WS_POPUP,
    };
    use windows::core::{Interface, PCWSTR, w};

    use crate::ops::to_utf16_nul;

    if paths.is_empty() {
        return Err(ShellError::Validation("未提供右键目标路径".to_string()));
    }
    if !is_background && paths.len() > 1 {
        // Compare native `OsStr` parent paths verbatim to respect NTFS per-directory case sensitivity.
        let first_parent = paths[0].parent();
        let same_parent = paths.iter().skip(1).all(|p| p.parent() == first_parent);
        if !same_parent {
            return Err(ShellError::Validation(
                "Cross-directory multi-selection is not supported by legacy Shell extensions"
                    .to_string(),
            ));
        }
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

    // SAFETY: Standard built-in hidden `"STATIC"` window owned by this STA worker thread.
    let host_hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW,
            w!("STATIC"),
            w!(""),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            None,
            None,
        )
    }
    .map_err(|e| ShellError::Windows(format!("创建右键宿主窗口失败: {e}")))?;

    let context_menu: IContextMenu = if is_background {
        let dir_w = to_utf16_nul(&paths[0]);
        let mut abs_pidl: *mut ITEMIDLIST = std::ptr::null_mut();
        // SAFETY: `dir_w` is NUL-terminated UTF-16; `abs_pidl` receives an owned PIDL.
        let parse_res =
            unsafe { SHParseDisplayName(PCWSTR(dir_w.as_ptr()), None, &mut abs_pidl, 0, None) };
        if let Err(e) = parse_res {
            // SAFETY: Cleanup temporary host window on early error.
            let _ = unsafe { DestroyWindow(host_hwnd) };
            return Err(ShellError::Windows(format!("解析目录路径失败: {e}")));
        }
        let _guard = PidlGuard(abs_pidl);
        // SAFETY: Bind the directory itself as `IShellFolder` for its background view context menu.
        let folder: IShellFolder = match unsafe { SHBindToObject(None, _guard.0, None) } {
            Ok(f) => f,
            Err(e) => {
                // SAFETY: Cleanup temporary host window on early error.
                let _ = unsafe { DestroyWindow(host_hwnd) };
                return Err(ShellError::Windows(format!(
                    "绑定目录 ShellFolder 失败: {e}"
                )));
            }
        };
        // SAFETY: Queries true directory background `IContextMenu` via `CreateViewObject`.
        match unsafe { folder.CreateViewObject(host_hwnd) } {
            Ok(cm) => cm,
            Err(e) => {
                // SAFETY: Cleanup temporary host window on early error.
                let _ = unsafe { DestroyWindow(host_hwnd) };
                return Err(ShellError::Windows(format!("获取目录背景菜单失败: {e}")));
            }
        }
    } else {
        let mut pidl_guards = Vec::with_capacity(paths.len());
        let mut child_pidls: Vec<*const ITEMIDLIST> = Vec::with_capacity(paths.len());
        let mut parent_folder: Option<IShellFolder> = None;

        for path in paths {
            let path_w = to_utf16_nul(path);
            let mut abs_pidl: *mut ITEMIDLIST = std::ptr::null_mut();
            // SAFETY: `path_w` is NUL-terminated UTF-16; `abs_pidl` receives an owned PIDL.
            let parse_res = unsafe {
                SHParseDisplayName(PCWSTR(path_w.as_ptr()), None, &mut abs_pidl, 0, None)
            };
            if let Err(e) = parse_res {
                // SAFETY: Cleanup temporary host window on early error.
                let _ = unsafe { DestroyWindow(host_hwnd) };
                return Err(ShellError::Windows(format!("解析 Shell 路径失败: {e}")));
            }
            let guard = PidlGuard(abs_pidl);
            let mut rel_pidl: *mut ITEMIDLIST = std::ptr::null_mut();
            // SAFETY: `guard.0` stays alive inside `pidl_guards` past `GetUIObjectOf`.
            let folder: IShellFolder = match unsafe { SHBindToParent(guard.0, Some(&mut rel_pidl)) }
            {
                Ok(f) => f,
                Err(e) => {
                    // SAFETY: Cleanup temporary host window on early error.
                    let _ = unsafe { DestroyWindow(host_hwnd) };
                    return Err(ShellError::Windows(format!("绑定父级目录失败: {e}")));
                }
            };
            if parent_folder.is_none() {
                parent_folder = Some(folder);
            }
            child_pidls.push(rel_pidl.cast_const());
            pidl_guards.push(guard);
        }

        let Some(folder) = parent_folder else {
            // SAFETY: Cleanup temporary host window.
            let _ = unsafe { DestroyWindow(host_hwnd) };
            return Err(ShellError::Windows("未解析到有效父目录".to_string()));
        };

        // SAFETY: `child_pidls` borrow from `pidl_guards`.
        match unsafe { folder.GetUIObjectOf(host_hwnd, &child_pidls, None) } {
            Ok(cm) => cm,
            Err(e) => {
                // SAFETY: Cleanup temporary host window.
                let _ = unsafe { DestroyWindow(host_hwnd) };
                return Err(ShellError::Windows(format!("获取系统右键接口失败: {e}")));
            }
        }
    };

    // SAFETY: Fresh Win32 popup menu handle.
    let hmenu = match unsafe { CreatePopupMenu() } {
        Ok(m) => m,
        Err(e) => {
            // SAFETY: Cleanup temporary host window.
            let _ = unsafe { DestroyWindow(host_hwnd) };
            return Err(ShellError::Windows(format!("创建菜单句柄失败: {e}")));
        }
    };

    // SAFETY: Populate `hmenu` with registered Windows Shell context menu extensions.
    if let Err(e) = unsafe {
        context_menu.QueryContextMenu(
            hmenu,
            0,
            ID_CMD_FIRST,
            ID_CMD_LAST,
            CMF_NORMAL | CMF_EXPLORE,
        )
    }
    .ok()
    {
        // SAFETY: Cleanup allocated menu handle on failure.
        let _ = unsafe { DestroyMenu(hmenu) };
        // SAFETY: Cleanup allocated temporary host window on failure.
        let _ = unsafe { DestroyWindow(host_hwnd) };
        return Err(ShellError::Windows(format!("填充系统右键菜单失败: {e}")));
    }

    let cm2: Option<IContextMenu2> = context_menu.cast().ok();
    let items = extract_hmenu_items(hmenu, cm2.as_ref(), 0);
    let session = NativeMenuSession {
        context_menu,
        hmenu,
        host_hwnd,
        refresh_dir,
    };
    Ok((session, items))
}

#[cfg(not(windows))]
pub fn prepare_native_menu_session(
    _paths: &[PathBuf],
    _is_background: bool,
    refresh_dir: PathBuf,
) -> Result<(NativeMenuSession, Vec<NativeMenuItem>), ShellError> {
    Ok((NativeMenuSession { refresh_dir }, Vec::new()))
}

impl NativeMenuSession {
    /// Invoke a selected command ID from this live Windows Shell `IContextMenu` session.
    #[cfg(windows)]
    pub fn invoke(&self, cmd_id: u32) -> Result<bool, ShellError> {
        use windows::Win32::UI::Shell::CMINVOKECOMMANDINFO;
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
        use windows::core::PCSTR;

        if cmd_id < ID_CMD_FIRST {
            return Ok(false);
        }
        let invoke = CMINVOKECOMMANDINFO {
            cbSize: std::mem::size_of::<CMINVOKECOMMANDINFO>() as u32,
            hwnd: self.host_hwnd,
            lpVerb: PCSTR((cmd_id - ID_CMD_FIRST) as usize as *const u8),
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        };
        // SAFETY: `invoke` carries the command offset returned from this live `IContextMenu`.
        unsafe { self.context_menu.InvokeCommand(&invoke) }
            .map_err(|e| ShellError::Windows(format!("执行右键菜单命令失败: {e}")))?;
        Ok(true)
    }

    #[cfg(not(windows))]
    pub fn invoke(&self, _cmd_id: u32) -> Result<bool, ShellError> {
        Ok(false)
    }
}

#[cfg(windows)]
fn extract_hmenu_items(
    hmenu: windows::Win32::UI::WindowsAndMessaging::HMENU,
    cm2: Option<&windows::Win32::UI::Shell::IContextMenu2>,
    depth: u8,
) -> Vec<NativeMenuItem> {
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        GetMenuItemCount, GetMenuItemInfoW, MENUITEMINFOW, MFS_DISABLED, MFT_SEPARATOR,
        MIIM_BITMAP, MIIM_FTYPE, MIIM_ID, MIIM_STATE, MIIM_STRING, MIIM_SUBMENU, WM_INITMENUPOPUP,
    };
    use windows::core::PWSTR;

    // Extract top level (depth 0) and cascading submenu level (depth 1) matching GPUI's menu UI.
    if depth > 1 {
        return Vec::new();
    }

    // SAFETY: `hmenu` is a live menu handle owned by this session.
    let count = unsafe { GetMenuItemCount(Some(hmenu)) };
    if count <= 0 {
        return Vec::new();
    }

    let mut raw_items = Vec::with_capacity(count as usize);
    for idx in 0..(count as u32) {
        let mut info = MENUITEMINFOW {
            cbSize: std::mem::size_of::<MENUITEMINFOW>() as u32,
            fMask: MIIM_FTYPE | MIIM_ID | MIIM_STATE | MIIM_SUBMENU | MIIM_BITMAP | MIIM_STRING,
            ..Default::default()
        };
        // SAFETY: First call queries metadata and required string length (`info.cch`).
        if unsafe { GetMenuItemInfoW(hmenu, idx, true, &mut info) }.is_err() {
            continue;
        }

        if (info.fType & MFT_SEPARATOR).0 != 0 {
            raw_items.push(NativeMenuItem {
                cmd_id: None,
                label: String::new(),
                is_separator: true,
                disabled: false,
                icon: None,
                children: Vec::new(),
            });
            continue;
        }

        let mut text = String::new();
        if info.cch > 0 {
            let mut buf = vec![0u16; (info.cch + 1) as usize];
            let mut str_info = MENUITEMINFOW {
                cbSize: std::mem::size_of::<MENUITEMINFOW>() as u32,
                fMask: MIIM_STRING,
                dwTypeData: PWSTR(buf.as_mut_ptr()),
                cch: buf.len() as u32,
                ..Default::default()
            };
            // SAFETY: `buf` has space for `info.cch + 1` UTF-16 code units.
            if unsafe { GetMenuItemInfoW(hmenu, idx, true, &mut str_info) }.is_ok() {
                let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
                text = clean_menu_label(&String::from_utf16_lossy(&buf[..end]));
            }
        }
        if text.is_empty() {
            continue;
        }

        let disabled = (info.fState & MFS_DISABLED).0 != 0;
        let icon = hbitmap_to_bgra(info.hbmpItem);

        let children = if !info.hSubMenu.is_invalid() {
            // Trigger lazy submenu initialization (e.g. `7-Zip`, `Send To`) via `IContextMenu2`.
            if let Some(cm) = cm2 {
                // SAFETY: Standard Win32 `WM_INITMENUPOPUP` notification for submenu handle.
                let _ = unsafe {
                    cm.HandleMenuMsg(
                        WM_INITMENUPOPUP,
                        WPARAM(info.hSubMenu.0 as usize),
                        LPARAM(idx as isize),
                    )
                };
            }
            extract_hmenu_items(info.hSubMenu, cm2, depth + 1)
        } else {
            Vec::new()
        };

        let cmd_id = if !info.hSubMenu.is_invalid() {
            None
        } else if info.wID >= ID_CMD_FIRST {
            Some(info.wID)
        } else {
            None
        };

        // Drop empty submenus whose handler refused lazy init cleanly only if disabled and empty.
        if cmd_id.is_none() && children.is_empty() {
            continue;
        }

        raw_items.push(NativeMenuItem {
            cmd_id,
            label: text,
            is_separator: false,
            disabled,
            icon,
            children,
        });
    }

    coalesce_separators(raw_items)
}

#[cfg(windows)]
fn hbitmap_to_bgra(hbmp: windows::Win32::Graphics::Gdi::HBITMAP) -> Option<IconPixels> {
    use std::ffi::c_void;
    use windows::Win32::Graphics::Gdi::{
        BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC,
        GetDIBits, GetObjectW, HGDIOBJ,
    };

    // Guard against null and Win32 `HBMMENU_*` sentinel pseudo-handles (`-1` and `1..=11`).
    let raw = hbmp.0 as isize;
    if raw <= 0xFFFF || raw == -1 {
        return None;
    }

    let mut bmp = BITMAP::default();
    // SAFETY: `hbmp` is a Shell-owned `HBITMAP` alive during `extract_hmenu_items`; never deleted here.
    let got = unsafe {
        GetObjectW(
            HGDIOBJ(hbmp.0),
            std::mem::size_of::<BITMAP>() as i32,
            Some((&mut bmp as *mut BITMAP).cast::<c_void>()),
        )
    };
    if got == 0 || bmp.bmWidth <= 0 || bmp.bmHeight <= 0 || bmp.bmWidth > 128 || bmp.bmHeight > 128
    {
        return None;
    }

    let width = bmp.bmWidth as u32;
    let height = bmp.bmHeight as u32;
    // SAFETY: Temporary memory DC deleted immediately before returning.
    let hdc = unsafe { CreateCompatibleDC(None) };
    if hdc.is_invalid() {
        return None;
    }

    let mut bi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width as i32,
            biHeight: -(height as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };

    let mut bgra = vec![0u8; (width * height * 4) as usize];
    // SAFETY: `bgra` matches top-down 32-bit BGRA dimensions.
    let lines = unsafe {
        GetDIBits(
            hdc,
            hbmp,
            0,
            height,
            Some(bgra.as_mut_ptr().cast::<c_void>()),
            &mut bi,
            DIB_RGB_COLORS,
        )
    };
    // SAFETY: Frees temporary memory DC.
    let _ = unsafe { DeleteDC(hdc) };
    if lines == 0 {
        return None;
    }

    // Legacy 24-bit menu bitmaps may yield alpha=0 across all pixels; promote opaque alpha cleanly.
    let any_alpha = bgra.as_chunks::<4>().0.iter().any(|px| px[3] != 0);
    if !any_alpha {
        for px in bgra.as_chunks_mut::<4>().0 {
            if px[0] != 0 || px[1] != 0 || px[2] != 0 {
                px[3] = 255;
            }
        }
    }

    Some(IconPixels {
        width,
        height,
        bgra,
    })
}

/// Strip Win32 `&` accelerator markers while preserving escaped `&&` and trimming trailing tabs.
pub(crate) fn clean_menu_label(raw: &str) -> String {
    let main_part = raw.split('\t').next().unwrap_or(raw).trim();
    let mut out = String::with_capacity(main_part.len());
    let mut chars = main_part.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '&' {
            if chars.peek() == Some(&'&') {
                out.push('&');
                let _ = chars.next();
            }
        } else {
            out.push(ch);
        }
    }
    out.trim().to_string()
}

/// Remove leading, trailing, and consecutive duplicate separators.
fn coalesce_separators(items: Vec<NativeMenuItem>) -> Vec<NativeMenuItem> {
    let mut out: Vec<NativeMenuItem> = Vec::with_capacity(items.len());
    for item in items {
        if item.is_separator && (out.is_empty() || out.last().is_some_and(|prev| prev.is_separator))
        {
            continue;
        }
        out.push(item);
    }
    while out.last().is_some_and(|last| last.is_separator) {
        out.pop();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_win32_menu_mnemonics_and_coalesces_separators() {
        assert_eq!(clean_menu_label("打开方式(&H)..."), "打开方式(H)...");
        assert_eq!(clean_menu_label("Cut\tCtrl+X"), "Cut");
        assert_eq!(clean_menu_label("Copy && Paste"), "Copy & Paste");

        let sep = || NativeMenuItem {
            cmd_id: None,
            label: String::new(),
            is_separator: true,
            disabled: false,
            icon: None,
            children: Vec::new(),
        };
        let entry = |id: u32, name: &str| NativeMenuItem {
            cmd_id: Some(id),
            label: name.to_string(),
            is_separator: false,
            disabled: false,
            icon: None,
            children: Vec::new(),
        };

        let cleaned = coalesce_separators(vec![
            sep(),
            entry(1, "Open"),
            sep(),
            sep(),
            entry(2, "Props"),
            sep(),
        ]);
        assert_eq!(cleaned.len(), 3);
        assert_eq!(cleaned[0].label, "Open");
        assert!(cleaned[1].is_separator);
        assert_eq!(cleaned[2].label, "Props");
    }
}

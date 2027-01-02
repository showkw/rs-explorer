use std::fs::OpenOptions;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use rs_explorer_core::fs_win::validate_entry_name;
use rs_explorer_core::win_profile::{ShellNewKind, sanitize_shell_new_stem};

use crate::ShellError;

/// Parameters for instantiating a Windows `ShellNew` file type off the UI thread.
#[derive(Debug, Clone)]
pub struct CreateShellNewArgs {
    pub dir: PathBuf,
    pub base_stem: String,
    pub ext: String,
    pub kind: ShellNewKind,
}

/// Open the native Windows "Open With" dialog (`SHOpenWithDialog`) for `path`.
#[cfg(windows)]
pub fn open_with_dialog(hwnd_raw: isize, path: &Path) -> Result<(), ShellError> {
    use std::ffi::c_void;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::Shell::{
        OAIF_ALLOW_REGISTRATION, OAIF_EXEC, OPENASINFO, SHOpenWithDialog,
    };
    use windows::core::PCWSTR;

    let path_w = crate::ops::to_utf16_nul(path);
    let info = OPENASINFO {
        pcszFile: PCWSTR(path_w.as_ptr()),
        pcszClass: PCWSTR::null(),
        oaifInFlags: OAIF_ALLOW_REGISTRATION | OAIF_EXEC,
    };
    // SAFETY: `info` and `path_w` stay alive across `SHOpenWithDialog`.
    let res = unsafe { SHOpenWithDialog(Some(HWND(hwnd_raw as *mut c_void)), &info) };
    if let Err(err) = res {
        let code = (err.code().0 & 0xFFFF) as u32;
        // `ERROR_CANCELLED` (1223) when user dismisses the dialog is not an error.
        if code == 1223 {
            return Ok(());
        }
        return Err(ShellError::Windows(format!("打开方式弹窗失败: {err}")));
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn open_with_dialog(_hwnd_raw: isize, _path: &Path) -> Result<(), ShellError> {
    Ok(())
}

/// Launch an executable or script elevated via Windows UAC (`runas` verb).
#[cfg(windows)]
pub fn run_as_admin(hwnd_raw: isize, path: &Path) -> Result<(), ShellError> {
    use std::ffi::c_void;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    use windows::core::{PCWSTR, w};

    let path_w = crate::ops::to_utf16_nul(path);
    // SAFETY: `path_w` is NUL-terminated UTF-16.
    let rc = unsafe {
        ShellExecuteW(
            Some(HWND(hwnd_raw as *mut c_void)),
            w!("runas"),
            PCWSTR(path_w.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    if (rc.0 as isize) <= 32 {
        return Err(ShellError::Windows(format!(
            "以管理员身份运行失败 (code={})",
            rc.0 as isize
        )));
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn run_as_admin(_hwnd_raw: isize, _path: &Path) -> Result<(), ShellError> {
    Ok(())
}

/// Create a new empty text file in `dir`, appending ` (2)`, ` (3)`, ... on collision.
pub fn create_text_file(dir: &Path, base_stem: &str) -> Result<PathBuf, ShellError> {
    create_new_file_with_bytes(dir, base_stem, "txt", b"")
}

/// Create a new valid minimal 1x1 24-bit BMP image in `dir` matching Windows "New -> Bitmap image".
pub fn create_bmp_file(dir: &Path, base_stem: &str) -> Result<PathBuf, ShellError> {
    // Minimal 58-byte valid 1x1 white 24-bit Windows BMP header + pixel payload.
    const MINIMAL_BMP: [u8; 58] = [
        b'B', b'M', 58, 0, 0, 0, 0, 0, 0, 0, 54, 0, 0, 0, 40, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1,
        0, 24, 0, 0, 0, 0, 0, 4, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 255, 255,
        255, 0,
    ];
    create_new_file_with_bytes(dir, base_stem, "bmp", &MINIMAL_BMP)
}

/// Create a new valid empty ZIP archive (22-byte EOCD record) matching Windows "Compressed (zipped) Folder".
pub fn create_empty_zip(dir: &Path, base_stem: &str) -> Result<PathBuf, ShellError> {
    const EMPTY_ZIP_EOCD: [u8; 22] = [
        0x50, 0x4B, 0x05, 0x06, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
    ];
    create_new_file_with_bytes(dir, base_stem, "zip", &EMPTY_ZIP_EOCD)
}

/// Create a new file from a discovered Windows `ShellNew` registry template (`NullFile`, `Data`,
/// or a validated read-only `TemplateFile`), appending ` (2)`, ` (3)`, ... on name collision.
pub fn create_shell_new_file(args: &CreateShellNewArgs) -> Result<PathBuf, ShellError> {
    let ext = args.ext.trim().trim_start_matches('.');
    if ext.is_empty()
        || ext.len() > 24
        || !ext
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(ShellError::Validation("无效的新建扩展名".to_string()));
    }
    let stem = sanitize_shell_new_stem(&args.base_stem, ext);
    match &args.kind {
        ShellNewKind::NullFile => create_new_file_with_bytes(&args.dir, &stem, ext, b""),
        ShellNewKind::Data(bytes) => create_new_file_with_bytes(&args.dir, &stem, ext, bytes),
        ShellNewKind::TemplateFile(tpl) => {
            let bytes = std::fs::read(tpl)?;
            create_new_file_with_bytes(&args.dir, &stem, ext, &bytes)
        }
    }
}

/// Spawn a detached `rs-explorer` window opened at `dir`, explicitly bypassing single-instance IPC.
pub fn open_new_window(exe: &Path, dir: &Path) -> Result<(), ShellError> {
    Command::new(exe)
        .arg("--new-window")
        .arg(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|e| ShellError::Windows(format!("打开新窗口失败: {e}")))
}

/// Launch the native Windows "Folder Options" dialog (`rundll32.exe shell32.dll,Options_RunDLL 0`).
pub fn open_folder_options() -> Result<(), ShellError> {
    #[cfg(windows)]
    {
        let rundll = crate::ops::resolve_system32_exe("rundll32.exe")?;
        let mut cmd = Command::new(rundll);
        cmd.arg("shell32.dll,Options_RunDLL")
            .arg("0")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        cmd.spawn()
            .map_err(|e| ShellError::Windows(format!("打开系统文件夹选项失败: {e}")))?;
    }
    Ok(())
}

/// Launch the native Windows "Map Network Drive" or "Disconnect Network Drive" dialog.
pub fn open_network_drive_dialog(connect: bool) -> Result<(), ShellError> {
    #[cfg(windows)]
    {
        let entry = if connect {
            "shell32.dll,SHHelpShortcuts_RunDLL Connect"
        } else {
            "shell32.dll,SHHelpShortcuts_RunDLL Disconnect"
        };
        let rundll = crate::ops::resolve_system32_exe("rundll32.exe")?;
        let mut cmd = Command::new(rundll);
        for arg in entry.split(' ') {
            cmd.arg(arg);
        }
        cmd.stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        cmd.spawn()
            .map_err(|e| ShellError::Windows(format!("打开网络驱动器向导失败: {e}")))?;
    }
    #[cfg(not(windows))]
    {
        let _ = connect;
    }
    Ok(())
}

/// True when `target` is either a real directory or a virtual Windows Shell namespace CLSID
/// (`This PC`, `Home` / `Quick Access`, `Network`, `Linux (WSL)`) handled internally by `rs-explorer`.
#[must_use]
pub fn is_navigable_shortcut_target(target: &Path) -> bool {
    if target.is_dir() {
        return true;
    }
    let s = target.to_string_lossy().to_ascii_lowercase();
    s.contains("{20d04fe0-3aea-1069-a2d8-08002b30309d}")
        || s.contains("{f874310e-b6b7-47dc-bc84-b9e6b38f5903}")
        || s.contains("{679f85cb-0220-4080-b29b-5540cc05aab6}")
        || s.contains("{f02c1a0d-be21-4350-88b0-7367fc96ef3c}")
        || s.contains("{208d2c60-3aea-1069-a2d7-08002b30309d}")
        || s.contains("{b2b4a4d1-2754-4140-a2eb-9a76d9d7cdc6}")
}

/// Resolve a Windows `.lnk` shortcut's target path or Shell PIDL (including virtual namespace
/// shortcuts like `此电脑.lnk` / `This PC`, `Network`, `Home`, and Known Folder PIDLs) via COM
/// `IShellLinkW` + `IPersistFile` so clicking them navigates inside `rs-explorer` instead of
/// launching Windows `explorer.exe`.
#[cfg(windows)]
#[must_use]
pub fn resolve_shortcut_target(lnk_path: &Path) -> Option<PathBuf> {
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree, IPersistFile, STGM,
    };
    use windows::Win32::UI::Shell::{
        IShellItem, IShellLinkW, SHCreateItemFromIDList, SIGDN_DESKTOPABSOLUTEPARSING,
        SIGDN_FILESYSPATH, ShellLink,
    };
    use windows::core::{Interface, PCWSTR};

    // SAFETY: Runs on COM STA thread; creates standard `ShellLink` COM object.
    let link: IShellLinkW =
        unsafe { CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER) }.ok()?;
    let persist: IPersistFile = link.cast().ok()?;
    let lnk_w = crate::ops::to_utf16_nul(lnk_path);
    // SAFETY: `lnk_w` is NUL-terminated UTF-16; `STGM(0)` is `STGM_READ`.
    unsafe { persist.Load(PCWSTR(lnk_w.as_ptr()), STGM(0)) }.ok()?;

    let mut target_buf = [0u16; 1024];
    // SAFETY: `target_buf` is writable UTF-16 buffer; `pfd = null_mut()` is explicitly permitted.
    if unsafe { link.GetPath(&mut target_buf, std::ptr::null_mut(), 0) }.is_ok() {
        let len = target_buf
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(target_buf.len());
        if len > 0 {
            let resolved = PathBuf::from(String::from_utf16_lossy(&target_buf[..len]));
            // Handle shortcuts explicitly targeting `explorer.exe shell:MyComputerFolder` or `::{CLSID}`.
            if resolved
                .file_name()
                .is_some_and(|n| n.eq_ignore_ascii_case("explorer.exe"))
            {
                let mut arg_buf = [0u16; 1024];
                // SAFETY: `arg_buf` is writable UTF-16 buffer.
                if unsafe { link.GetArguments(&mut arg_buf) }.is_ok() {
                    let alen = arg_buf
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(arg_buf.len());
                    let args = String::from_utf16_lossy(&arg_buf[..alen]);
                    if let Some(virt) = parse_explorer_shortcut_args(&args) {
                        return Some(virt);
                    }
                }
            }
            if !resolved.as_os_str().is_empty() {
                return Some(resolved);
            }
        }
    }

    // Fallback to Shell PIDL (`GetIDList`) for virtual namespace shortcuts (`此电脑.lnk`, Known Folders).
    // SAFETY: `GetIDList` allocates an ITEMIDLIST freed via `CoTaskMemFree`.
    let pidl = unsafe { link.GetIDList() }.ok()?;
    if pidl.is_null() {
        return None;
    }
    // SAFETY: `pidl` is a non-null ITEMIDLIST returned by `IShellLinkW::GetIDList`.
    let item_res: Result<IShellItem, _> = unsafe { SHCreateItemFromIDList(pidl) };
    // SAFETY: Frees PIDL allocated by `IShellLinkW::GetIDList`.
    unsafe { CoTaskMemFree(Some(pidl.cast())) };
    let item = item_res.ok()?;

    for sigdn in [SIGDN_FILESYSPATH, SIGDN_DESKTOPABSOLUTEPARSING] {
        // SAFETY: `item` is valid; returned COM string is freed via `CoTaskMemFree`.
        if let Ok(raw) = unsafe { item.GetDisplayName(sigdn) } {
            // SAFETY: Valid NUL-terminated UTF-16 string.
            let text = unsafe { raw.to_string() }.ok();
            // SAFETY: Frees COM task memory allocated by `GetDisplayName`.
            unsafe { CoTaskMemFree(Some(raw.0.cast())) };
            if let Some(s) = text.filter(|t| !t.trim().is_empty()) {
                return Some(PathBuf::from(s));
            }
        }
    }
    None
}

#[cfg(windows)]
fn parse_explorer_shortcut_args(args: &str) -> Option<PathBuf> {
    let low = args.trim().to_ascii_lowercase();
    if low.contains("20d04fe0-3aea-1069-a2d8-08002b30309d") || low.contains("mycomputerfolder") {
        return Some(PathBuf::from("::{20D04FE0-3AEA-1069-A2D8-08002B30309D}"));
    }
    if low.contains("f874310e-b6b7-47dc-bc84-b9e6b38f5903")
        || low.contains("679f85cb-0220-4080-b29b-5540cc05aab6")
    {
        return Some(PathBuf::from("::{F874310E-B6B7-47DC-BC84-B9E6B38F5903}"));
    }
    if low.contains("f02c1a0d-be21-4350-88b0-7367fc96ef3c")
        || low.contains("208d2c60-3aea-1069-a2d7-08002b30309d")
        || low.contains("networkplacesfolder")
    {
        return Some(PathBuf::from("::{F02C1A0D-BE21-4350-88B0-7367FC96EF3C}"));
    }
    let cleaned = args.trim().trim_matches('"');
    let p = PathBuf::from(cleaned);
    p.is_dir().then_some(p)
}

#[cfg(not(windows))]
#[must_use]
pub fn resolve_shortcut_target(_lnk_path: &Path) -> Option<PathBuf> {
    None
}

/// Launch the native Windows "Create Shortcut" wizard rooted in `dir`.
pub fn open_new_shortcut_wizard(dir: &Path) -> Result<(), ShellError> {
    #[cfg(windows)]
    {
        let rundll = crate::ops::resolve_system32_exe("rundll32.exe")?;
        let mut cmd = Command::new(rundll);
        cmd.arg("appwiz.cpl,NewLinkHere")
            .arg(dir)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        cmd.spawn()
            .map_err(|e| ShellError::Windows(format!("启动新建快捷方式向导失败: {e}")))?;
    }
    #[cfg(not(windows))]
    {
        let _ = dir;
    }
    Ok(())
}

fn create_new_file_with_bytes(
    dir: &Path,
    base_stem: &str,
    ext: &str,
    bytes: &[u8],
) -> Result<PathBuf, ShellError> {
    use std::io::Write;
    validate_entry_name(base_stem).map_err(|e| ShellError::Validation(e.to_string()))?;
    let mut candidate = dir.join(format!("{base_stem}.{ext}"));
    let mut suffix = 2u32;
    while candidate.exists() {
        candidate = dir.join(format!("{base_stem} ({suffix}).{ext}"));
        suffix = suffix.saturating_add(1);
    }
    let mut f = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&candidate)?;
    if !bytes.is_empty() {
        f.write_all(bytes)?;
    }
    Ok(candidate)
}

/// Create a real Windows `.lnk` shortcut beside `target` via COM `IShellLinkW` + `IPersistFile`.
#[cfg(windows)]
pub fn create_shortcut(target: &Path) -> Result<PathBuf, ShellError> {
    let parent = target
        .parent()
        .ok_or_else(|| ShellError::Validation("无法为根目录创建快捷方式".to_string()))?;
    create_shortcut_in_dir(target, parent)
}

/// Create a real Windows `.lnk` shortcut inside `dest_dir` pointing to `target`.
#[cfg(windows)]
pub fn create_shortcut_in_dir(target: &Path, dest_dir: &Path) -> Result<PathBuf, ShellError> {
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IPersistFile};
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
    use windows::core::{Interface, PCWSTR};

    let work_dir = target.parent().unwrap_or(dest_dir);
    let stem = target
        .file_stem()
        .or_else(|| target.file_name())
        .map_or_else(|| "item".to_string(), |s| s.to_string_lossy().into_owned());
    let mut lnk_path = dest_dir.join(format!("{stem} - Shortcut.lnk"));
    let mut suffix = 2u32;
    while lnk_path.exists() {
        lnk_path = dest_dir.join(format!("{stem} - Shortcut ({suffix}).lnk"));
        suffix = suffix.saturating_add(1);
    }

    // SAFETY: Running on dedicated COM STA thread; creates standard `ShellLink` COM object.
    let link: IShellLinkW = unsafe { CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER) }
        .map_err(|e| ShellError::Windows(format!("创建 ShellLink 实例失败: {e}")))?;
    let target_w = crate::ops::to_utf16_nul(target);
    // SAFETY: `target_w` is NUL-terminated UTF-16.
    unsafe { link.SetPath(PCWSTR(target_w.as_ptr())) }
        .map_err(|e| ShellError::Windows(format!("设置快捷方式目标失败: {e}")))?;
    let parent_w = crate::ops::to_utf16_nul(work_dir);
    // SAFETY: `parent_w` is NUL-terminated UTF-16.
    let _ = unsafe { link.SetWorkingDirectory(PCWSTR(parent_w.as_ptr())) };

    let persist: IPersistFile = link
        .cast()
        .map_err(|e| ShellError::Windows(format!("获取 IPersistFile 失败: {e}")))?;
    let lnk_w = crate::ops::to_utf16_nul(&lnk_path);
    // SAFETY: Saves `.lnk` atomically to `lnk_path`.
    unsafe { persist.Save(PCWSTR(lnk_w.as_ptr()), true) }
        .map_err(|e| ShellError::Windows(format!("保存快捷方式失败: {e}")))?;
    Ok(lnk_path)
}

#[cfg(not(windows))]
pub fn create_shortcut(_target: &Path) -> Result<PathBuf, ShellError> {
    Err(ShellError::Windows("仅支持 Windows 快捷方式".to_string()))
}

#[cfg(not(windows))]
pub fn create_shortcut_in_dir(_target: &Path, _dest_dir: &Path) -> Result<PathBuf, ShellError> {
    Err(ShellError::Windows("仅支持 Windows 快捷方式".to_string()))
}

/// Pin or unpin a folder in Windows native Quick Access using Windows Shell's canonical verb
/// (`pintohome` / `unpinfromhome`) so Windows's own Quick Access database updates safely.
#[cfg(windows)]
pub fn pin_quick_access(path: &Path, pin: bool) -> Result<(), ShellError> {
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;
    use windows::core::{PCWSTR, w};

    let path_w = crate::ops::to_utf16_nul(path);
    let verb = if pin {
        w!("pintohome")
    } else {
        w!("unpinfromhome")
    };
    // SAFETY: `path_w` is NUL-terminated UTF-16; invokes built-in Windows Quick Access verb.
    let rc = unsafe {
        ShellExecuteW(
            None,
            verb,
            PCWSTR(path_w.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_HIDE,
        )
    };
    if (rc.0 as isize) <= 32 {
        return Err(ShellError::Windows(format!(
            "更新 Windows 快速访问失败 (code={})",
            rc.0 as isize
        )));
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn pin_quick_access(_path: &Path, _pin: bool) -> Result<(), ShellError> {
    Ok(())
}

pub use crate::archive::{compress_to_zip, extract_archive};

/// Apply the embedded Windows `.ico` resource (ID `1`) to a live top-level HWND so both the
/// taskbar button, Alt+Tab switcher, and titlebar show the custom `rs-explorer` icon.
#[cfg(windows)]
pub fn apply_embedded_window_icon(hwnd_raw: isize) {
    use std::ffi::c_void;
    use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{
        GetSystemMetrics, ICON_BIG, ICON_SMALL, IMAGE_ICON, LR_DEFAULTCOLOR, LR_SHARED, LoadImageW,
        SM_CXICON, SM_CXSMICON, SM_CYICON, SM_CYSMICON, SendMessageW, WM_SETICON,
    };
    use windows::core::PCWSTR;

    if hwnd_raw == 0 {
        return;
    }
    let hwnd = HWND(hwnd_raw as *mut c_void);
    // SAFETY: Queries current executable module handle (static for process lifetime).
    let Ok(hmod) = (unsafe { GetModuleHandleW(None) }) else {
        return;
    };
    let hinst = HINSTANCE(hmod.0);
    let res_id = PCWSTR::from_raw(std::ptr::without_provenance::<u16>(1));

    // SAFETY: Standard Win32 system metric & shared icon resource queries (`LR_SHARED` needs no destroy).
    unsafe {
        let big_w = GetSystemMetrics(SM_CXICON).max(32);
        let big_h = GetSystemMetrics(SM_CYICON).max(32);
        if let Ok(big) = LoadImageW(
            Some(hinst),
            res_id,
            IMAGE_ICON,
            big_w,
            big_h,
            LR_DEFAULTCOLOR | LR_SHARED,
        ) {
            let _ = SendMessageW(
                hwnd,
                WM_SETICON,
                Some(WPARAM(ICON_BIG as usize)),
                Some(LPARAM(big.0 as isize)),
            );
        }

        let sm_w = GetSystemMetrics(SM_CXSMICON).max(16);
        let sm_h = GetSystemMetrics(SM_CYSMICON).max(16);
        if let Ok(small) = LoadImageW(
            Some(hinst),
            res_id,
            IMAGE_ICON,
            sm_w,
            sm_h,
            LR_DEFAULTCOLOR | LR_SHARED,
        ) {
            let _ = SendMessageW(
                hwnd,
                WM_SETICON,
                Some(WPARAM(ICON_SMALL as usize)),
                Some(LPARAM(small.0 as isize)),
            );
        }
    }
}

#[cfg(not(windows))]
pub fn apply_embedded_window_icon(_hwnd_raw: isize) {}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use crate::worker_guard::ComStaGuard;
    use tempfile::tempdir;

    #[test]
    fn resolves_folder_lnk_shortcut_target_to_directory() {
        let _com = ComStaGuard::init();
        let root = tempdir().expect("tempdir");
        let sub = root.path().join("TargetFolder");
        std::fs::create_dir(&sub).expect("mkdir");
        let lnk = create_shortcut(&sub).expect("create lnk");
        let resolved = resolve_shortcut_target(&lnk).expect("resolve lnk");
        assert!(resolved.is_dir());
        assert_eq!(
            resolved.file_name().and_then(|n| n.to_str()),
            Some("TargetFolder")
        );
        assert!(is_navigable_shortcut_target(Path::new(
            "::{20D04FE0-3AEA-1069-A2D8-08002B30309D}"
        )));
        assert_eq!(
            parse_explorer_shortcut_args("shell:MyComputerFolder"),
            Some(PathBuf::from("::{20D04FE0-3AEA-1069-A2D8-08002B30309D}"))
        );
    }

    #[test]
    fn creates_shell_new_files_from_null_data_and_template() {
        let root = tempdir().expect("tempdir");
        let f1 = create_shell_new_file(&CreateShellNewArgs {
            dir: root.path().to_path_buf(),
            base_stem: "Markdown File".to_string(),
            ext: "md".to_string(),
            kind: ShellNewKind::NullFile,
        })
        .expect("nullfile");
        assert!(f1.is_file());
        assert_eq!(std::fs::read(&f1).unwrap(), b"");

        let f2 = create_shell_new_file(&CreateShellNewArgs {
            dir: root.path().to_path_buf(),
            base_stem: "Markdown File".to_string(),
            ext: "md".to_string(),
            kind: ShellNewKind::Data(b"# Hello\n".to_vec()),
        })
        .expect("collision data");
        assert!(f2.file_name().unwrap().to_string_lossy().contains("(2)"));
        assert_eq!(std::fs::read(&f2).unwrap(), b"# Hello\n");

        let f3 = create_shell_new_file(&CreateShellNewArgs {
            dir: root.path().to_path_buf(),
            base_stem: "FromTpl".to_string(),
            ext: "md".to_string(),
            kind: ShellNewKind::TemplateFile(f2),
        })
        .expect("template copy");
        assert_eq!(std::fs::read(&f3).unwrap(), b"# Hello\n");
    }
}

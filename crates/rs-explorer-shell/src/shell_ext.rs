use std::fs::OpenOptions;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use rs_explorer_core::fs_win::validate_entry_name;

use crate::ShellError;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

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

/// Launch the native Windows "Create Shortcut" wizard rooted in `dir`.
pub fn open_new_shortcut_wizard(dir: &Path) -> Result<(), ShellError> {
    #[cfg(windows)]
    {
        let mut cmd = Command::new("rundll32.exe");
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
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IPersistFile};
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
    use windows::core::{Interface, PCWSTR};

    let parent = target
        .parent()
        .ok_or_else(|| ShellError::Validation("无法为根目录创建快捷方式".to_string()))?;
    let stem = target
        .file_stem()
        .or_else(|| target.file_name())
        .map_or_else(|| "item".to_string(), |s| s.to_string_lossy().into_owned());
    let mut lnk_path = parent.join(format!("{stem} - Shortcut.lnk"));
    let mut suffix = 2u32;
    while lnk_path.exists() {
        lnk_path = parent.join(format!("{stem} - Shortcut ({suffix}).lnk"));
        suffix = suffix.saturating_add(1);
    }

    // SAFETY: Running on dedicated COM STA thread; creates standard `ShellLink` COM object.
    let link: IShellLinkW = unsafe { CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER) }
        .map_err(|e| ShellError::Windows(format!("创建 ShellLink 实例失败: {e}")))?;
    let target_w = crate::ops::to_utf16_nul(target);
    // SAFETY: `target_w` is NUL-terminated UTF-16.
    unsafe { link.SetPath(PCWSTR(target_w.as_ptr())) }
        .map_err(|e| ShellError::Windows(format!("设置快捷方式目标失败: {e}")))?;
    let parent_w = crate::ops::to_utf16_nul(parent);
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

/// Compress one or more sibling paths into a `.zip` archive using Windows' built-in `tar.exe`
/// (libarchive `bsdtar`, zero extra dependencies, native UTF-8 & directory support).
pub fn compress_to_zip(paths: &[PathBuf]) -> Result<PathBuf, ShellError> {
    if paths.is_empty() {
        return Err(ShellError::Validation("未选择要压缩的项目".to_string()));
    }
    let parent = paths[0]
        .parent()
        .ok_or_else(|| ShellError::Validation("无法压缩根目录".to_string()))?;
    if !paths.iter().all(|p| p.parent() == Some(parent)) {
        return Err(ShellError::Validation(
            "压缩项目必须位于同一目录下".to_string(),
        ));
    }

    let base_stem = paths[0]
        .file_stem()
        .or_else(|| paths[0].file_name())
        .map_or_else(
            || "Archive".to_string(),
            |s| s.to_string_lossy().into_owned(),
        );
    // Write into a short, filename-independent temporary archive (avoids NTFS 255-char component
    // overflow on long source filenames) and publish atomically without clobbering existing ZIPs.
    let pid = std::process::id();
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let tmp_zip = parent.join(format!(".rsexp-{pid}-{nonce:x}.tmp.zip"));

    let mut cmd = tar_command();
    cmd.arg("-a")
        .arg("-c")
        .arg("-f")
        .arg(&tmp_zip)
        .arg("-C")
        .arg(parent)
        .arg("--");
    for p in paths {
        let name = p
            .file_name()
            .ok_or_else(|| ShellError::Validation("无效的文件路径".to_string()))?;
        // Prefix relative names with `./` so bsdtar never interprets `@filename` as archive inclusion.
        let mut rel = std::ffi::OsString::from("./");
        rel.push(name);
        cmd.arg(rel);
    }

    let output = cmd.output();
    let output = match output {
        Ok(o) => o,
        Err(e) => {
            let _ = std::fs::remove_file(&tmp_zip);
            return Err(ShellError::Io(e));
        }
    };
    if !output.status.success() {
        let _ = std::fs::remove_file(&tmp_zip);
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(ShellError::Windows(format!(
            "压缩 ZIP 失败: {}",
            stderr.trim()
        )));
    }

    // Atomically publish without clobbering any existing `.zip` created concurrently (works on
    // NTFS, exFAT, and FAT32 alike using Win32 `MoveFileExW` without `MOVEFILE_REPLACE_EXISTING`).
    let mut suffix = 1u32;
    let final_zip = loop {
        let candidate = if suffix == 1 {
            parent.join(format!("{base_stem}.zip"))
        } else {
            parent.join(format!("{base_stem} ({suffix}).zip"))
        };
        match move_no_replace(&tmp_zip, &candidate) {
            Ok(()) => break candidate,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && suffix < 10_000 => {
                suffix = suffix.saturating_add(1);
            }
            Err(e) => {
                let _ = std::fs::remove_file(&tmp_zip);
                return Err(ShellError::Io(e));
            }
        }
    };
    Ok(final_zip)
}

#[cfg(windows)]
fn move_no_replace(src: &Path, dst: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, ERROR_FILE_EXISTS};
    use windows::Win32::Storage::FileSystem::{MOVE_FILE_FLAGS, MoveFileExW};
    use windows::core::PCWSTR;

    let src_w: Vec<u16> = src.as_os_str().encode_wide().chain(Some(0)).collect();
    let dst_w: Vec<u16> = dst.as_os_str().encode_wide().chain(Some(0)).collect();
    // SAFETY: Both buffers are NUL-terminated UTF-16 paths valid across `MoveFileExW`.
    // Passing flags `0` (no `MOVEFILE_REPLACE_EXISTING`) guarantees atomic fail-if-exists semantics.
    match unsafe {
        MoveFileExW(
            PCWSTR(src_w.as_ptr()),
            PCWSTR(dst_w.as_ptr()),
            MOVE_FILE_FLAGS(0),
        )
    } {
        Ok(()) => Ok(()),
        Err(err) => {
            let code = (err.code().0 & 0xFFFF) as u32;
            if code == ERROR_ALREADY_EXISTS.0 || code == ERROR_FILE_EXISTS.0 {
                Err(std::io::Error::new(std::io::ErrorKind::AlreadyExists, err))
            } else {
                Err(std::io::Error::from_raw_os_error(code as i32))
            }
        }
    }
}

#[cfg(not(windows))]
fn move_no_replace(src: &Path, dst: &Path) -> std::io::Result<()> {
    std::fs::hard_link(src, dst)?;
    let _ = std::fs::remove_file(src);
    Ok(())
}

/// Extract a ZIP / 7z / TAR / GZ / ZST archive into a dedicated sibling folder via Windows `tar.exe`.
pub fn extract_archive(archive: &Path) -> Result<PathBuf, ShellError> {
    let parent = archive
        .parent()
        .ok_or_else(|| ShellError::Validation("无效的压缩包路径".to_string()))?;
    let stem = archive.file_stem().map_or_else(
        || "Extracted".to_string(),
        |s| s.to_string_lossy().into_owned(),
    );
    let mut suffix = 1u32;
    let dest_dir = loop {
        let candidate = if suffix == 1 {
            parent.join(&stem)
        } else {
            parent.join(format!("{stem} ({suffix})"))
        };
        match std::fs::create_dir(&candidate) {
            Ok(()) => break candidate,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && suffix < 10_000 => {
                suffix = suffix.saturating_add(1);
            }
            Err(e) => return Err(ShellError::Io(e)),
        }
    };

    let output = tar_command()
        .arg("-x")
        .arg("-f")
        .arg(archive)
        .arg("-C")
        .arg(&dest_dir)
        .output()?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(ShellError::Windows(format!(
            "解压缩失败: {}",
            stderr.trim()
        )));
    }
    Ok(dest_dir)
}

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

fn tar_command() -> Command {
    #[cfg(windows)]
    let exe = {
        let sys_tar = PathBuf::from(r"C:\Windows\System32\tar.exe");
        if sys_tar.exists() {
            sys_tar
        } else {
            PathBuf::from("tar.exe")
        }
    };
    #[cfg(not(windows))]
    let exe = PathBuf::from("tar");

    let mut cmd = Command::new(exe);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compress_and_extract_zip_round_trip() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let file_a = tmp.path().join("hello_中文.txt");
        std::fs::write(&file_a, b"rs-explorer zip payload").expect("write");

        let zip_path = compress_to_zip(&[file_a]).expect("compress zip");
        assert!(zip_path.is_file());

        let extracted = extract_archive(&zip_path).expect("extract zip");
        let restored = extracted.join("hello_中文.txt");
        assert_eq!(
            std::fs::read(&restored).expect("read restored"),
            b"rs-explorer zip payload"
        );

        // `@`-prefixed files must never be treated by bsdtar as archive inclusion directives,
        // and compressing a second time must never overwrite an existing `.zip`.
        let at_file = tmp.path().join("@note.txt");
        std::fs::write(&at_file, b"at-prefix-safe").expect("write @note");
        let zip1 = compress_to_zip(std::slice::from_ref(&at_file)).expect("compress @note #1");
        let zip2 = compress_to_zip(&[at_file]).expect("compress @note #2");
        assert_ne!(zip1, zip2);
        let ext_at = extract_archive(&zip1).expect("extract @note");
        assert_eq!(
            std::fs::read(ext_at.join("@note.txt")).expect("read @note"),
            b"at-prefix-safe"
        );
    }
}

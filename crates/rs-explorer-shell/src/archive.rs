use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use rs_explorer_core::archive_fs::libarchive::{
    resolve_system_tar_exe, verify_safe_extracted_file,
};
use rs_explorer_core::ipc::win_sec::{has_reparse_point_in_chain, is_reparse_point_path};

use crate::ShellError;
use crate::worker::archive_dotnet::{
    ARCHIVE_OP_TIMEOUT, MAX_ARCHIVE_EXTRACT_BYTES, compress_via_dotnet_zip,
    extract_single_member_via_dotnet_zip, extract_via_dotnet_zip, preflight_verify_tar_archive,
    run_command_with_timeout, verify_extracted_tree_safe,
};

/// Compress one or more sibling paths into a `.zip` archive without overwriting existing archives.
/// Uses Windows' built-in `tar.exe` (`bsdtar`) for pure-ASCII paths and UTF-8 `.NET ZipArchive`
/// when paths contain non-ASCII Unicode (avoiding legacy ANSI codepage corruption on `en-US` hosts).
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
    // Validate top-level inputs BEFORE backend dispatch so reparse points always fail explicitly
    // rather than falling back and silently producing an empty/incomplete archive.
    if has_reparse_point_in_chain(parent) || paths.iter().any(|p| is_reparse_point_path(p)) {
        return Err(ShellError::Validation(
            "无法压缩符号链接或目录联接（重解析点）".to_string(),
        ));
    }

    let base_stem = paths[0]
        .file_stem()
        .or_else(|| paths[0].file_name())
        .map_or_else(
            || "Archive".to_string(),
            |s| s.to_string_lossy().into_owned(),
        );
    let pid = std::process::id();
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let tmp_zip = parent.join(format!(".rsexp-{pid}-{nonce:x}.tmp.zip"));

    let all_ascii =
        parent.to_string_lossy().is_ascii() && paths.iter().all(|p| p.to_string_lossy().is_ascii());

    let tar_ok = if all_ascii {
        compress_via_tar(parent, paths, &tmp_zip).is_ok()
    } else {
        false
    };

    if !tar_ok {
        let _ = std::fs::remove_file(&tmp_zip);
        if let Err(err) = compress_via_dotnet_zip(parent, paths, &tmp_zip) {
            let _ = std::fs::remove_file(&tmp_zip);
            return Err(err);
        }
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

/// Safely extract a single member from a `.zip` archive into a versioned cache keyed by
/// `(zip_path, file_len, mtime)` using staging-and-rename atomicity so replaced archives or
/// failed extractions never return stale or partial files, and Unicode member paths extract
/// ONLY the requested member (never the full archive).
pub fn open_zip_member(zip_path: &Path, member: &str) -> Result<PathBuf, ShellError> {
    if matches!(
        rs_explorer_core::archive_fs::detect_archive_format(zip_path),
        Some(rs_explorer_core::archive_fs::ArchiveFormat::LibArchive)
    ) {
        return rs_explorer_core::archive_fs::extract_archive_member(zip_path, member)
            .map_err(ShellError::Io);
    }
    let Some(clean) = rs_explorer_core::archive_fs::sanitize_zip_member_path(member) else {
        return Err(ShellError::Validation("非法的压缩包内部路径".to_string()));
    };
    let meta = std::fs::metadata(zip_path)?;
    let modified_ns = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0u128, |d| d.as_nanos());

    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for b in zip_path.to_string_lossy().as_bytes() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    for b in meta.len().to_le_bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    for b in modified_ns.to_le_bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }

    let cache_root = std::env::temp_dir().join("rs-explorer-zip-open");
    let dest = cache_root.join(format!("{h:016x}"));
    if has_reparse_point_in_chain(&dest) {
        return Err(ShellError::Validation(
            "归档缓存目录存在非法重解析点".to_string(),
        ));
    }
    let out_file = dest.join(clean.replace('/', "\\"));
    if out_file.is_file() && verify_safe_extracted_file(&dest, &out_file).is_ok() {
        return Ok(out_file);
    }

    let pid = std::process::id();
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    std::fs::create_dir_all(&cache_root)?;
    if has_reparse_point_in_chain(&cache_root) {
        return Err(ShellError::Validation(
            "归档暂存根目录存在非法重解析点".to_string(),
        ));
    }
    let stage = cache_root.join(format!(".stage-{pid}-{nonce:x}"));
    std::fs::create_dir(&stage)?;
    let staged_file = stage.join(clean.replace('/', "\\"));

    let extract_res = (|| -> Result<(), ShellError> {
        if zip_path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("tar"))
        {
            let found = rs_explorer_core::archive_fs::tar::extract_tar_member_to_file(
                zip_path,
                &clean,
                &staged_file,
            )?;
            if found && staged_file.is_file() {
                return Ok(());
            }
            return Err(ShellError::Windows("未能从 TAR 归档提取该文件".to_string()));
        }
        if !zip_path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("zip"))
        {
            return Err(ShellError::Validation(
                "不支持单文件提取的归档格式".to_string(),
            ));
        }
        // Extract `.zip` single member strictly through our 64 KiB stream-counting extractor
        // (enforces real <= 2 GiB decompressed stream limit, UTF-8 paths, and zero dirty fallback).
        extract_single_member_via_dotnet_zip(zip_path, &clean, &staged_file)
    })();

    if let Err(err) = extract_res {
        let _ = std::fs::remove_dir_all(&stage);
        return Err(err);
    }
    if let Err(err) = verify_safe_extracted_file(&stage, &staged_file) {
        let _ = std::fs::remove_dir_all(&stage);
        return Err(ShellError::Io(err));
    }
    if has_reparse_point_in_chain(&dest) {
        let _ = std::fs::remove_dir_all(&stage);
        return Err(ShellError::Validation(
            "归档缓存目标存在非法重解析点".to_string(),
        ));
    }
    if let Some(parent) = out_file.parent() {
        std::fs::create_dir_all(parent)?;
    }
    if has_reparse_point_in_chain(&out_file) {
        let _ = std::fs::remove_dir_all(&stage);
        return Err(ShellError::Validation(
            "归档缓存目标路径存在非法重解析点".to_string(),
        ));
    }
    match move_no_replace(&staged_file, &out_file) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(e) => {
            let _ = std::fs::remove_dir_all(&stage);
            return Err(ShellError::Io(e));
        }
    }
    let _ = std::fs::remove_dir_all(&stage);
    // Unconditionally verify the final published/existing cache file before handing it to ShellExecuteW.
    verify_safe_extracted_file(&dest, &out_file).map_err(ShellError::Io)?;
    Ok(out_file)
}

/// Extract a ZIP / 7z / TAR / GZ / ZST archive into a dedicated unique sibling folder.
pub fn extract_archive(archive: &Path) -> Result<PathBuf, ShellError> {
    let parent = archive
        .parent()
        .ok_or_else(|| ShellError::Validation("无效的压缩包路径".to_string()))?;
    if has_reparse_point_in_chain(parent) {
        return Err(ShellError::Validation(
            "解压父目录链存在非法重解析点".to_string(),
        ));
    }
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

    let is_zip = archive
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("zip"));

    // Extract `.zip` archives exclusively via our 64 KiB stream-counting `.NET` extractor
    // (real <= 2 GiB decompressed byte cap, <= 200k entries, UTF-8 safe, zero dirty-dir fallback).
    if is_zip {
        if let Err(err) = extract_via_dotnet_zip(archive, &dest_dir) {
            let _ = std::fs::remove_dir_all(&dest_dir);
            return Err(err);
        }
        return Ok(dest_dir);
    }

    // Pre-flight verify non-ZIP archives (`7z`/`tar`/`gz`/`zst`/`rar`) BEFORE writing to disk.
    if let Err(err) = preflight_verify_tar_archive(archive, tar_command()?) {
        let _ = std::fs::remove_dir_all(&dest_dir);
        return Err(err);
    }

    let mut cmd = tar_command()?;
    cmd.args(["-x", "--no-same-owner", "--no-same-permissions", "-f"])
        .arg(archive)
        .arg("-C")
        .arg(&dest_dir);
    let output = run_command_with_timeout(cmd, ARCHIVE_OP_TIMEOUT);
    if let Ok(ref out) = output
        && out.status.success()
    {
        if let Err(err) = verify_extracted_tree_safe(&dest_dir, MAX_ARCHIVE_EXTRACT_BYTES) {
            let _ = std::fs::remove_dir_all(&dest_dir);
            return Err(err);
        }
        return Ok(dest_dir);
    }

    let _ = std::fs::remove_dir_all(&dest_dir);
    match output {
        Ok(out) => {
            let stderr = String::from_utf8_lossy(&out.stderr);
            let stdout = String::from_utf8_lossy(&out.stdout);
            let detail = if !stderr.trim().is_empty() {
                stderr.trim()
            } else {
                stdout.trim()
            };
            Err(ShellError::Windows(format!("解压缩失败: {detail}")))
        }
        Err(err) => Err(err),
    }
}

fn compress_via_tar(parent: &Path, paths: &[PathBuf], tmp_zip: &Path) -> Result<(), ShellError> {
    if rs_explorer_core::ipc::win_sec::is_reparse_point_path(parent)
        || paths
            .iter()
            .any(|p| rs_explorer_core::ipc::win_sec::is_reparse_point_path(p))
    {
        return Err(ShellError::Validation(
            "压缩跳过符号链接/重解析点以防目录循环或越界".to_string(),
        ));
    }
    let mut cmd = tar_command()?;
    cmd.arg("-a")
        .arg("-c")
        .arg("-f")
        .arg(tmp_zip)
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
    let output = run_command_with_timeout(cmd, ARCHIVE_OP_TIMEOUT)?;
    if output.status.success() {
        Ok(())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        Err(ShellError::Windows(format!(
            "压缩 ZIP 失败: {}",
            stderr.trim()
        )))
    }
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

fn tar_command() -> Result<Command, ShellError> {
    let exe = resolve_system_tar_exe().map_err(ShellError::Io)?;
    let mut cmd = Command::new(exe);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    Ok(cmd)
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
        // Streaming ZIP extraction must preserve member LastWriteTime (within DOS 2s granularity).
        let orig_mtime = std::fs::metadata(tmp.path().join("hello_中文.txt"))
            .and_then(|m| m.modified())
            .expect("orig mtime");
        let rest_mtime = std::fs::metadata(&restored)
            .and_then(|m| m.modified())
            .expect("restored mtime");
        let diff = orig_mtime
            .duration_since(rest_mtime)
            .or_else(|e| Ok::<_, std::time::SystemTimeError>(e.duration()))
            .expect("mtime diff");
        assert!(
            diff <= std::time::Duration::from_secs(4),
            "ZIP streaming extraction must preserve LastWriteTime (diff={diff:?})"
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

        // Single-member Chinese extraction must NOT extract sibling files AND must reflect updated archives.
        let cn_a = tmp.path().join("中文文档.txt");
        let cn_b = tmp.path().join("另一个文件.txt");
        std::fs::write(&cn_a, b"v1-payload").expect("write cn_a");
        std::fs::write(&cn_b, b"do-not-extract").expect("write cn_b");
        let cn_zip = compress_to_zip(&[cn_a.clone(), cn_b]).expect("compress cn");
        let opened_v1 = open_zip_member(&cn_zip, "中文文档.txt").expect("open v1");
        assert_eq!(std::fs::read(&opened_v1).unwrap(), b"v1-payload");
        assert!(!opened_v1.parent().unwrap().join("另一个文件.txt").exists());

        std::fs::write(&cn_a, b"v2-updated-longer-payload").expect("write v2");
        let cn_zip_v2 = compress_to_zip(&[cn_a]).expect("compress v2");
        std::fs::copy(&cn_zip_v2, &cn_zip).expect("replace zip");
        let opened_v2 = open_zip_member(&cn_zip, "中文文档.txt").expect("open v2");
        assert_eq!(
            std::fs::read(&opened_v2).unwrap(),
            b"v2-updated-longer-payload"
        );
    }
}

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::ShellError;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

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

    let dest = std::env::temp_dir()
        .join("rs-explorer-zip-open")
        .join(format!("{h:016x}"));
    let out_file = dest.join(clean.replace('/', "\\"));
    if out_file.is_file() {
        return Ok(out_file);
    }

    let pid = std::process::id();
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let stage = std::env::temp_dir()
        .join("rs-explorer-zip-open")
        .join(format!(".stage-{pid}-{nonce:x}"));
    std::fs::create_dir_all(&stage)?;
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
        let ascii_ok = zip_path.to_string_lossy().is_ascii()
            && stage.to_string_lossy().is_ascii()
            && clean.is_ascii();
        if ascii_ok {
            let status = tar_command()
                .arg("-x")
                .arg("-f")
                .arg(zip_path)
                .arg("-C")
                .arg(&stage)
                .arg("--")
                .arg(&clean)
                .status()?;
            if status.success() && staged_file.is_file() {
                return Ok(());
            }
        }
        extract_single_member_via_dotnet_zip(zip_path, &clean, &staged_file)
    })();

    if let Err(err) = extract_res {
        let _ = std::fs::remove_dir_all(&stage);
        return Err(err);
    }
    if !staged_file.is_file() {
        let _ = std::fs::remove_dir_all(&stage);
        return Err(ShellError::Windows("未能从压缩包提取该文件".to_string()));
    }
    if let Some(parent) = out_file.parent() {
        std::fs::create_dir_all(parent)?;
    }
    match move_no_replace(&staged_file, &out_file) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && out_file.is_file() => {}
        Err(e) => {
            let _ = std::fs::remove_dir_all(&stage);
            return Err(ShellError::Io(e));
        }
    }
    let _ = std::fs::remove_dir_all(&stage);
    Ok(out_file)
}

/// Extract a ZIP / 7z / TAR / GZ / ZST archive into a dedicated unique sibling folder.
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

    let is_zip = archive
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("zip"));
    let ascii_paths = archive.to_string_lossy().is_ascii() && dest_dir.to_string_lossy().is_ascii();

    if is_zip && !ascii_paths {
        if let Err(err) = extract_via_dotnet_zip(archive, &dest_dir) {
            let _ = std::fs::remove_dir_all(&dest_dir);
            return Err(err);
        }
        return Ok(dest_dir);
    }

    let output = tar_command()
        .arg("-x")
        .arg("-f")
        .arg(archive)
        .arg("-C")
        .arg(&dest_dir)
        .output()?;
    if output.status.success() {
        return Ok(dest_dir);
    }

    if is_zip && extract_via_dotnet_zip(archive, &dest_dir).is_ok() {
        return Ok(dest_dir);
    }

    let stderr = String::from_utf8_lossy(&output.stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let detail = if !stderr.trim().is_empty() {
        stderr.trim()
    } else {
        stdout.trim()
    };
    Err(ShellError::Windows(format!("解压缩失败: {detail}")))
}

fn compress_via_tar(parent: &Path, paths: &[PathBuf], tmp_zip: &Path) -> Result<(), ShellError> {
    let mut cmd = tar_command();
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
    let output = cmd.output()?;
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
fn compress_via_dotnet_zip(
    parent: &Path,
    paths: &[PathBuf],
    tmp_zip: &Path,
) -> Result<(), ShellError> {
    let pid = std::process::id();
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let list_file = std::env::temp_dir().join(format!("rsexp-zip-list-{pid}-{nonce:x}.txt"));
    let mut payload = String::new();
    for p in paths {
        payload.push_str(&p.to_string_lossy());
        payload.push('\n');
    }
    std::fs::write(&list_file, payload.as_bytes())?;

    let script = r#"
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.IO.Compression
Add-Type -AssemblyName System.IO.Compression.FileSystem
$root = [System.IO.Path]::GetFullPath($env:RS_ZIP_ROOT).TrimEnd('\')
$items = [System.IO.File]::ReadAllLines($env:RS_ZIP_LIST, [System.Text.Encoding]::UTF8)
$fs = [System.IO.File]::Open($env:RS_ZIP_OUT, [System.IO.FileMode]::CreateNew, [System.IO.FileAccess]::Write)
try {
  $zip = New-Object System.IO.Compression.ZipArchive($fs, [System.IO.Compression.ZipArchiveMode]::Create, $false, [System.Text.Encoding]::UTF8)
  try {
    foreach ($raw in $items) {
      if ([string]::IsNullOrWhiteSpace($raw)) { continue }
      $full = [System.IO.Path]::GetFullPath($raw)
      if ([System.IO.File]::Exists($full)) {
        $rel = $full.Substring($root.Length + 1).Replace('\', '/')
        [void][System.IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip, $full, $rel, [System.IO.Compression.CompressionLevel]::Optimal)
      } elseif ([System.IO.Directory]::Exists($full)) {
        $addedAny = $false
        foreach ($f in [System.IO.Directory]::EnumerateFiles($full, '*', [System.IO.SearchOption]::AllDirectories)) {
          $rel = $f.Substring($root.Length + 1).Replace('\', '/')
          [void][System.IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip, $f, $rel, [System.IO.Compression.CompressionLevel]::Optimal)
          $addedAny = $true
        }
        if (-not $addedAny -and $full.Length -gt ($root.Length + 1)) {
          $relDir = $full.Substring($root.Length + 1).Replace('\', '/').TrimEnd('/') + '/'
          [void]$zip.CreateEntry($relDir)
        }
      }
    }
  } finally { $zip.Dispose() }
} finally { $fs.Dispose() }
"#;

    let output = hidden_powershell()
        .env("RS_ZIP_ROOT", parent)
        .env("RS_ZIP_LIST", &list_file)
        .env("RS_ZIP_OUT", tmp_zip)
        .arg("-Command")
        .arg(script)
        .output();
    let _ = std::fs::remove_file(&list_file);
    let output = output?;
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

#[cfg(not(windows))]
fn compress_via_dotnet_zip(
    _parent: &Path,
    _paths: &[PathBuf],
    _tmp_zip: &Path,
) -> Result<(), ShellError> {
    Err(ShellError::Windows("Unsupported platform".to_string()))
}

#[cfg(windows)]
fn extract_single_member_via_dotnet_zip(
    archive: &Path,
    member_norm: &str,
    dest_file: &Path,
) -> Result<(), ShellError> {
    if let Some(parent) = dest_file.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let script = r#"
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.IO.Compression
Add-Type -AssemblyName System.IO.Compression.FileSystem
$want = ($env:RS_ZIP_MEMBER -split '[/\\]' | Where-Object { $_ -and $_ -ne '.' }) -join '/'
$zip = [System.IO.Compression.ZipFile]::Open($env:RS_ZIP_SRC, [System.IO.Compression.ZipArchiveMode]::Read, [System.Text.Encoding]::UTF8)
try {
  $found = $null
  foreach ($entry in $zip.Entries) {
    $norm = ($entry.FullName -split '[/\\]' | Where-Object { $_ -and $_ -ne '.' }) -join '/'
    if ($norm.Equals($want, [System.StringComparison]::OrdinalIgnoreCase)) {
      $found = $entry
      break
    }
  }
  if ($null -eq $found) { throw "Member not found: $want" }
  [System.IO.Compression.ZipFileExtensions]::ExtractToFile($found, $env:RS_ZIP_OUT, $true)
} finally { $zip.Dispose() }
"#;
    let output = hidden_powershell()
        .env("RS_ZIP_SRC", archive)
        .env("RS_ZIP_MEMBER", member_norm)
        .env("RS_ZIP_OUT", dest_file)
        .arg("-Command")
        .arg(script)
        .output()?;
    if output.status.success() {
        Ok(())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        Err(ShellError::Windows(format!(
            "提取单个压缩包成员失败: {}",
            stderr.trim()
        )))
    }
}

#[cfg(not(windows))]
fn extract_single_member_via_dotnet_zip(
    _archive: &Path,
    _member_norm: &str,
    _dest_file: &Path,
) -> Result<(), ShellError> {
    Err(ShellError::Windows("Unsupported platform".to_string()))
}

#[cfg(windows)]
fn extract_via_dotnet_zip(archive: &Path, dest_dir: &Path) -> Result<(), ShellError> {
    let script = r#"
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.IO.Compression
Add-Type -AssemblyName System.IO.Compression.FileSystem
$destRoot = [System.IO.Path]::GetFullPath($env:RS_ZIP_DST).TrimEnd('\') + '\'
$zip = [System.IO.Compression.ZipFile]::Open($env:RS_ZIP_SRC, [System.IO.Compression.ZipArchiveMode]::Read, [System.Text.Encoding]::UTF8)
try {
  foreach ($entry in $zip.Entries) {
    $target = [System.IO.Path]::GetFullPath((Join-Path $destRoot $entry.FullName))
    if (-not $target.StartsWith($destRoot, [System.StringComparison]::OrdinalIgnoreCase)) {
      throw "Blocked Zip-Slip entry: $($entry.FullName)"
    }
    if ($entry.FullName.EndsWith('/') -or $entry.FullName.EndsWith('\')) {
      [void][System.IO.Directory]::CreateDirectory($target)
    } else {
      $dir = [System.IO.Path]::GetDirectoryName($target)
      if ($dir) { [void][System.IO.Directory]::CreateDirectory($dir) }
      [System.IO.Compression.ZipFileExtensions]::ExtractToFile($entry, $target, $true)
    }
  }
} finally { $zip.Dispose() }
"#;

    let output = hidden_powershell()
        .env("RS_ZIP_SRC", archive)
        .env("RS_ZIP_DST", dest_dir)
        .arg("-Command")
        .arg(script)
        .output()?;
    if output.status.success() {
        Ok(())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        Err(ShellError::Windows(format!(
            "解压缩失败: {}",
            stderr.trim()
        )))
    }
}

#[cfg(not(windows))]
fn extract_via_dotnet_zip(_archive: &Path, _dest_dir: &Path) -> Result<(), ShellError> {
    Err(ShellError::Windows("Unsupported platform".to_string()))
}

#[cfg(windows)]
fn hidden_powershell() -> Command {
    use std::os::windows::process::CommandExt;
    let mut cmd = Command::new(r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe");
    cmd.args([
        "-NoProfile",
        "-NonInteractive",
        "-ExecutionPolicy",
        "Bypass",
    ])
    .stdin(Stdio::null())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .creation_flags(CREATE_NO_WINDOW);
    cmd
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

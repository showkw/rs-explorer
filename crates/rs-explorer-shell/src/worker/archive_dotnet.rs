//! Bounded, reparse-safe `.NET` ZIP helpers and post-extraction tree verification for `archive.rs`.

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

use crate::ShellError;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Hard wall-clock timeout for a single archive compress/extract invocation on the STA thread.
pub(crate) const ARCHIVE_OP_TIMEOUT: Duration = Duration::from_secs(60);
/// Hard ceiling on total extracted bytes per archive (2 GiB) to mitigate archive bombs.
pub(crate) const MAX_ARCHIVE_EXTRACT_BYTES: u64 = 2 * 1024 * 1024 * 1024;
/// Hard ceiling on extracted entry count per archive.
pub(crate) const MAX_ARCHIVE_EXTRACT_ENTRIES: usize = 200_000;

/// Run a child command with bounded wall-clock timeout and non-blocking stdout/stderr drains,
/// killing and reaping the child immediately on timeout so the COM STA worker never wedges.
pub(crate) fn run_command_with_timeout(
    mut cmd: Command,
    timeout: Duration,
) -> Result<Output, ShellError> {
    use std::io::Read;
    let mut child = cmd.spawn()?;
    let mut out_pipe = child.stdout.take();
    let mut err_pipe = child.stderr.take();

    let out_t = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(ref mut p) = out_pipe {
            let _ = p.take(2 * 1024 * 1024).read_to_end(&mut buf);
        }
        buf
    });
    let err_t = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(ref mut p) = err_pipe {
            let _ = p.take(2 * 1024 * 1024).read_to_end(&mut buf);
        }
        buf
    });

    let start = Instant::now();
    let status = loop {
        if let Some(st) = child.try_wait()? {
            break st;
        }
        if start.elapsed() >= timeout {
            let _ = child.kill();
            let _ = child.wait();
            let _ = out_t.join();
            let _ = err_t.join();
            return Err(ShellError::Windows(
                "压缩/解压操作超时，已自动终止以保护主界面响应".to_string(),
            ));
        }
        std::thread::sleep(Duration::from_millis(12));
    };

    let stdout = out_t.join().unwrap_or_default();
    let stderr = err_t.join().unwrap_or_default();
    Ok(Output {
        status,
        stdout,
        stderr,
    })
}

/// Iteratively verify an extracted directory tree contains ZERO symlinks/NTFS reparse points,
/// stays within `max_bytes` and `MAX_ARCHIVE_EXTRACT_ENTRIES`, and has no escaping links.
pub(crate) fn verify_extracted_tree_safe(root: &Path, max_bytes: u64) -> Result<(), ShellError> {
    if rs_explorer_core::ipc::win_sec::is_reparse_point_path(root) {
        return Err(ShellError::Validation(
            "解压目标目录存在非法重解析点".to_string(),
        ));
    }
    let mut stack = vec![root.to_path_buf()];
    let mut total_bytes = 0u64;
    let mut count = 0usize;

    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir)? {
            let entry = entry?;
            let path = entry.path();
            count += 1;
            if count > MAX_ARCHIVE_EXTRACT_ENTRIES {
                return Err(ShellError::Validation("归档条目数超出安全上限".to_string()));
            }
            let meta = std::fs::symlink_metadata(&path)?;
            if meta.file_type().is_symlink()
                || rs_explorer_core::ipc::win_sec::is_reparse_point_path(&path)
            {
                return Err(ShellError::Validation(format!(
                    "已拦截归档内的符号链接/重解析点: {}",
                    path.file_name().unwrap_or_default().to_string_lossy()
                )));
            }
            if meta.is_dir() {
                stack.push(path);
            } else {
                total_bytes = total_bytes.saturating_add(meta.len());
                if total_bytes > max_bytes {
                    return Err(ShellError::Validation(
                        "归档解压体积超出 2 GiB 安全上限".to_string(),
                    ));
                }
            }
        }
    }
    Ok(())
}

/// Stream-verify non-ZIP archives (`7z`/`tar`/`gz`/`zst`/`rar`) via `tar.exe --numeric-owner -tvf`
/// BEFORE extraction. Parses EVERY line through `core::archive_fs::libarchive::parse_tar_verbose_line`
/// (rejecting symlinks, hardlinks, device nodes, Tar-Slip `..`, and reserved names), enforces
/// <= 200,000 entries, <= 2 GiB declared bytes, <= 32 MiB listing stdout, and 15s timeout, killing
/// `tar.exe` immediately on any violation before a single byte is extracted to disk.
pub(crate) fn preflight_verify_tar_archive(
    archive: &Path,
    mut list_cmd: Command,
) -> Result<(), ShellError> {
    use std::io::{BufRead, BufReader, Read};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    const MAX_PREFLIGHT_STDOUT_BYTES: usize = 32 * 1024 * 1024;
    const MAX_PREFLIGHT_LINE_BYTES: usize = 64 * 1024;
    const PREFLIGHT_TIMEOUT: Duration = Duration::from_secs(15);

    list_cmd
        .args(["--numeric-owner", "-t", "-v", "-f"])
        .arg(archive);
    let mut child = list_cmd.spawn()?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| ShellError::Windows("归档预检无法获取 stdout".to_string()))?;
    let mut stderr_pipe = child.stderr.take();

    let abort_flag = Arc::new(AtomicBool::new(false));
    let reader_abort = Arc::clone(&abort_flag);

    let err_t = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(ref mut p) = stderr_pipe {
            let _ = p.take(64 * 1024).read_to_end(&mut buf);
        }
        buf
    });

    let out_t = std::thread::spawn(move || -> Result<(), ShellError> {
        let mut reader = BufReader::with_capacity(64 * 1024, stdout);
        let mut line_buf = Vec::with_capacity(512);
        let mut total_stdout = 0usize;
        let mut entries = 0usize;
        let mut total_bytes = 0u64;

        loop {
            if reader_abort.load(Ordering::Acquire) {
                return Err(ShellError::Windows("归档预检已中止".to_string()));
            }
            line_buf.clear();
            let n = reader
                .by_ref()
                .take((MAX_PREFLIGHT_LINE_BYTES + 1) as u64)
                .read_until(b'\n', &mut line_buf)?;
            if n == 0 {
                break;
            }
            if n > MAX_PREFLIGHT_LINE_BYTES {
                reader_abort.store(true, Ordering::Release);
                return Err(ShellError::Validation(
                    "归档预检单行输出超出安全上限".to_string(),
                ));
            }
            total_stdout = total_stdout.saturating_add(n);
            if total_stdout > MAX_PREFLIGHT_STDOUT_BYTES {
                reader_abort.store(true, Ordering::Release);
                return Err(ShellError::Validation(
                    "归档预检输出超出 32 MiB 安全上限".to_string(),
                ));
            }
            let line = String::from_utf8_lossy(&line_buf);
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            entries += 1;
            if entries > MAX_ARCHIVE_EXTRACT_ENTRIES {
                reader_abort.store(true, Ordering::Release);
                return Err(ShellError::Validation("归档条目数超出安全上限".to_string()));
            }
            let Some(parsed) =
                rs_explorer_core::archive_fs::libarchive::parse_tar_verbose_line(trimmed)
            else {
                reader_abort.store(true, Ordering::Release);
                return Err(ShellError::Validation(
                    "已拦截归档内的非法条目（符号链接/硬链接/设备节点或越界路径）".to_string(),
                ));
            };
            total_bytes = total_bytes.saturating_add(parsed.size);
            if total_bytes > MAX_ARCHIVE_EXTRACT_BYTES {
                reader_abort.store(true, Ordering::Release);
                return Err(ShellError::Validation(
                    "归档声明解压体积超出 2 GiB 安全上限".to_string(),
                ));
            }
        }
        Ok(())
    });

    let start = Instant::now();
    let status = loop {
        if abort_flag.load(Ordering::Acquire) {
            let _ = child.kill();
            let _ = child.wait();
            break None;
        }
        if let Some(st) = child.try_wait()? {
            break Some(st);
        }
        if start.elapsed() >= PREFLIGHT_TIMEOUT {
            abort_flag.store(true, Ordering::Release);
            let _ = child.kill();
            let _ = child.wait();
            let _ = out_t.join();
            let _ = err_t.join();
            return Err(ShellError::Windows("归档预检超时，已自动终止".to_string()));
        }
        std::thread::sleep(Duration::from_millis(8));
    };

    let parse_res = out_t
        .join()
        .unwrap_or_else(|_| Err(ShellError::Windows("归档预检线程异常".to_string())));
    let stderr = err_t.join().unwrap_or_default();
    parse_res?;
    match status {
        Some(st) if st.success() => Ok(()),
        _ => Err(ShellError::Windows(format!(
            "归档预检失败: {}",
            String::from_utf8_lossy(&stderr).trim()
        ))),
    }
}

#[cfg(windows)]
pub(crate) fn hidden_powershell() -> Result<Command, ShellError> {
    use std::os::windows::process::CommandExt;
    let exe = super::terminal::resolve_system32_exe(r"WindowsPowerShell\v1.0\powershell.exe")?;
    let mut cmd = Command::new(exe);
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
    Ok(cmd)
}

#[cfg(windows)]
pub(crate) fn compress_via_dotnet_zip(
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

    // Iterative stack traversal explicitly skipping all NTFS ReparsePoints (junctions/symlinks)
    // to prevent circular junction hangs or external directory exfiltration.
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
      if (([System.IO.File]::GetAttributes($full) -band [System.IO.FileAttributes]::ReparsePoint) -ne 0) { continue }
      if ([System.IO.File]::Exists($full)) {
        $rel = $full.Substring($root.Length + 1).Replace('\', '/')
        [void][System.IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip, $full, $rel, [System.IO.Compression.CompressionLevel]::Optimal)
      } elseif ([System.IO.Directory]::Exists($full)) {
        $stack = New-Object 'System.Collections.Generic.Stack[string]'
        $stack.Push($full)
        $addedAny = $false
        while ($stack.Count -gt 0) {
          $cur = $stack.Pop()
          foreach ($f in [System.IO.Directory]::EnumerateFiles($cur)) {
            if (([System.IO.File]::GetAttributes($f) -band [System.IO.FileAttributes]::ReparsePoint) -ne 0) { continue }
            $rel = $f.Substring($root.Length + 1).Replace('\', '/')
            [void][System.IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip, $f, $rel, [System.IO.Compression.CompressionLevel]::Optimal)
            $addedAny = $true
          }
          foreach ($d in [System.IO.Directory]::EnumerateDirectories($cur)) {
            if (([System.IO.File]::GetAttributes($d) -band [System.IO.FileAttributes]::ReparsePoint) -ne 0) { continue }
            $stack.Push($d)
          }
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

    let mut cmd = hidden_powershell()?;
    cmd.env("RS_ZIP_ROOT", parent)
        .env("RS_ZIP_LIST", &list_file)
        .env("RS_ZIP_OUT", tmp_zip)
        .arg("-Command")
        .arg(script);
    let output = run_command_with_timeout(cmd, ARCHIVE_OP_TIMEOUT);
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
pub(crate) fn compress_via_dotnet_zip(
    _parent: &Path,
    _paths: &[PathBuf],
    _tmp_zip: &Path,
) -> Result<(), ShellError> {
    Err(ShellError::Windows("Unsupported platform".to_string()))
}

#[cfg(windows)]
pub(crate) fn extract_single_member_via_dotnet_zip(
    archive: &Path,
    member_norm: &str,
    dest_file: &Path,
) -> Result<(), ShellError> {
    if let Some(parent) = dest_file.parent() {
        std::fs::create_dir_all(parent)?;
    }
    // Stream-copy with real decompressed byte counting (never trusts spoofable CD `entry.Length`).
    let script = r#"
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.IO.Compression
Add-Type -AssemblyName System.IO.Compression.FileSystem
$want = ($env:RS_ZIP_MEMBER -split '[/\\]' | Where-Object { $_ -and $_ -ne '.' }) -join '/'
$maxBytes = [int64]2147483648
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
  $buf = New-Object byte[] 65536
  $written = [int64]0
  $inStream = $found.Open()
  try {
    $outStream = [System.IO.File]::Open($env:RS_ZIP_OUT, [System.IO.FileMode]::Create, [System.IO.FileAccess]::Write, [System.IO.FileShare]::None)
    try {
      while (($n = $inStream.Read($buf, 0, $buf.Length)) -gt 0) {
        $written += $n
        if ($written -gt $maxBytes) { throw "Member decompressed stream exceeds 2 GiB safety limit" }
        $outStream.Write($buf, 0, $n)
      }
    } finally { $outStream.Dispose() }
    if ($found.LastWriteTime.Year -gt 1980) {
      [System.IO.File]::SetLastWriteTimeUtc($env:RS_ZIP_OUT, $found.LastWriteTime.UtcDateTime)
    }
  } catch {
    if ([System.IO.File]::Exists($env:RS_ZIP_OUT)) { [System.IO.File]::Delete($env:RS_ZIP_OUT) }
    throw
  } finally { $inStream.Dispose() }
} finally { $zip.Dispose() }
"#;
    let mut cmd = hidden_powershell()?;
    cmd.env("RS_ZIP_SRC", archive)
        .env("RS_ZIP_MEMBER", member_norm)
        .env("RS_ZIP_OUT", dest_file)
        .arg("-Command")
        .arg(script);
    let output = run_command_with_timeout(cmd, ARCHIVE_OP_TIMEOUT)?;
    if output.status.success() {
        Ok(())
    } else {
        let _ = std::fs::remove_file(dest_file);
        let stderr = String::from_utf8_lossy(&output.stderr);
        Err(ShellError::Windows(format!(
            "提取单个压缩包成员失败: {}",
            stderr.trim()
        )))
    }
}

#[cfg(not(windows))]
pub(crate) fn extract_single_member_via_dotnet_zip(
    _archive: &Path,
    _member_norm: &str,
    _dest_file: &Path,
) -> Result<(), ShellError> {
    Err(ShellError::Windows("Unsupported platform".to_string()))
}

#[cfg(windows)]
pub(crate) fn extract_via_dotnet_zip(archive: &Path, dest_dir: &Path) -> Result<(), ShellError> {
    // Explicit 64 KiB stream copy counting REAL decompressed bytes + entry count (immune to
    // spoofed Central Directory `entry.Length` ZIP bombs, Zip-Slip, and reserved device names).
    let script = r#"
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.IO.Compression
Add-Type -AssemblyName System.IO.Compression.FileSystem
$destRoot = [System.IO.Path]::GetFullPath($env:RS_ZIP_DST).TrimEnd('\') + '\'
$totalBytes = [int64]0
$maxBytes = [int64]2147483648
$entryCount = 0
$maxEntries = 200000
$buf = New-Object byte[] 65536
$zip = [System.IO.Compression.ZipFile]::Open($env:RS_ZIP_SRC, [System.IO.Compression.ZipArchiveMode]::Read, [System.Text.Encoding]::UTF8)
try {
  foreach ($entry in $zip.Entries) {
    $entryCount++
    if ($entryCount -gt $maxEntries) { throw "Archive exceeds 200000 entry safety limit" }
    $target = [System.IO.Path]::GetFullPath((Join-Path $destRoot $entry.FullName))
    if (-not $target.StartsWith($destRoot, [System.StringComparison]::OrdinalIgnoreCase)) {
      throw "Blocked Zip-Slip entry: $($entry.FullName)"
    }
    if ($entry.FullName.EndsWith('/') -or $entry.FullName.EndsWith('\')) {
      [void][System.IO.Directory]::CreateDirectory($target)
    } else {
      $dir = [System.IO.Path]::GetDirectoryName($target)
      if ($dir) { [void][System.IO.Directory]::CreateDirectory($dir) }
      $inStream = $entry.Open()
      try {
        $outStream = [System.IO.File]::Open($target, [System.IO.FileMode]::Create, [System.IO.FileAccess]::Write, [System.IO.FileShare]::None)
        try {
          while (($n = $inStream.Read($buf, 0, $buf.Length)) -gt 0) {
            $totalBytes += $n
            if ($totalBytes -gt $maxBytes) { throw "Archive decompressed stream exceeds 2 GiB safety limit" }
            $outStream.Write($buf, 0, $n)
          }
        } finally { $outStream.Dispose() }
        if ($entry.LastWriteTime.Year -gt 1980) {
          [System.IO.File]::SetLastWriteTimeUtc($target, $entry.LastWriteTime.UtcDateTime)
        }
      } finally { $inStream.Dispose() }
    }
  }
} finally { $zip.Dispose() }
"#;

    let mut cmd = hidden_powershell()?;
    cmd.env("RS_ZIP_SRC", archive)
        .env("RS_ZIP_DST", dest_dir)
        .arg("-Command")
        .arg(script);
    let output = run_command_with_timeout(cmd, ARCHIVE_OP_TIMEOUT)?;
    if output.status.success() {
        verify_extracted_tree_safe(dest_dir, MAX_ARCHIVE_EXTRACT_BYTES)
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        Err(ShellError::Windows(format!(
            "解压缩失败: {}",
            stderr.trim()
        )))
    }
}

#[cfg(not(windows))]
pub(crate) fn extract_via_dotnet_zip(_archive: &Path, _dest_dir: &Path) -> Result<(), ShellError> {
    Err(ShellError::Windows("Unsupported platform".to_string()))
}

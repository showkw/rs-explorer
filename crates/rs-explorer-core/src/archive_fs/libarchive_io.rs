use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
#[cfg(windows)]
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;

const MAX_TAR_STDERR_BYTES: usize = 64 * 1024;
static TEMP_SEQ: AtomicU64 = AtomicU64::new(1);

/// Resolve Windows' built-in `System32\tar.exe` strictly via Win32 `GetSystemDirectoryW`
/// and non-reparse verification (NEVER bare `"tar"` or mutable `%SystemRoot%`).
pub fn resolve_system_tar_exe() -> io::Result<PathBuf> {
    #[cfg(windows)]
    {
        let sys32 = crate::ipc::win_sec::windows_system32_dir().ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                "Failed to query trusted Windows System32 directory",
            )
        })?;
        let candidate = sys32.join("tar.exe");
        if candidate.is_file() && !crate::ipc::win_sec::is_reparse_point_path(&candidate) {
            Ok(candidate)
        } else {
            Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!(
                    "Trusted system tar.exe not found at {}",
                    candidate.display()
                ),
            ))
        }
    }
    #[cfg(not(windows))]
    {
        for p in ["/usr/bin/tar", "/bin/tar"] {
            let candidate = PathBuf::from(p);
            if candidate.is_file() {
                return Ok(candidate);
            }
        }
        Err(io::Error::new(
            io::ErrorKind::NotFound,
            "System tar executable not found",
        ))
    }
}

pub(crate) fn build_tar_command(tar_exe: &Path) -> Command {
    let mut cmd = Command::new(tar_exe);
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

pub(crate) struct BoundedOutput {
    pub(crate) status: ExitStatus,
    pub(crate) stdout: Vec<u8>,
    pub(crate) stderr: Vec<u8>,
    pub(crate) cancelled: bool,
}

pub(crate) fn run_bounded_command<C>(
    mut cmd: Command,
    timeout: Duration,
    max_stdout: usize,
    is_cancelled: &mut C,
) -> io::Result<BoundedOutput>
where
    C: FnMut() -> bool,
{
    let mut child = cmd.spawn()?;
    let stdout_pipe = child
        .stdout
        .take()
        .ok_or_else(|| io::Error::other("Missing stdout pipe"))?;
    let stderr_pipe = child
        .stderr
        .take()
        .ok_or_else(|| io::Error::other("Missing stderr pipe"))?;

    let overflowed = Arc::new(AtomicBool::new(false));
    let overflow_flag = Arc::clone(&overflowed);
    let out_handle =
        thread::spawn(move || read_bounded_stream(stdout_pipe, max_stdout, Some(&overflow_flag)));
    let err_handle =
        thread::spawn(move || read_bounded_stream(stderr_pipe, MAX_TAR_STDERR_BYTES, None));

    let start = Instant::now();
    let mut timed_out = false;
    let mut cancelled = false;
    let status = loop {
        if let Some(st) = child.try_wait()? {
            break st;
        }
        if is_cancelled() {
            cancelled = true;
            let _ = child.kill();
            break child.wait()?;
        }
        if overflowed.load(Ordering::Acquire) {
            let _ = child.kill();
            break child.wait()?;
        }
        if start.elapsed() >= timeout {
            timed_out = true;
            let _ = child.kill();
            break child.wait()?;
        }
        thread::sleep(Duration::from_millis(8));
    };

    let stdout = out_handle
        .join()
        .map_err(|_| io::Error::other("tar.exe stdout reader thread panicked"))??;
    let stderr = err_handle
        .join()
        .map_err(|_| io::Error::other("tar.exe stderr reader thread panicked"))??;

    if overflowed.load(Ordering::Acquire) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("Archive listing exceeded {max_stdout} byte safety limit"),
        ));
    }
    if timed_out {
        return Err(io::Error::new(
            io::ErrorKind::TimedOut,
            "tar.exe invocation timed out",
        ));
    }
    Ok(BoundedOutput {
        status,
        stdout,
        stderr,
        cancelled,
    })
}

fn read_bounded_stream<R: Read>(
    mut reader: R,
    limit: usize,
    overflow_flag: Option<&AtomicBool>,
) -> io::Result<Vec<u8>> {
    let mut buf = Vec::with_capacity(limit.min(8192));
    let mut chunk = [0u8; 8192];
    loop {
        match reader.read(&mut chunk) {
            Ok(0) => break,
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(err) => return Err(err),
            Ok(n) => {
                if buf.len().saturating_add(n) > limit {
                    if let Some(flag) = overflow_flag {
                        flag.store(true, Ordering::Release);
                    }
                    let remain = limit.saturating_sub(buf.len());
                    buf.extend_from_slice(&chunk[..remain]);
                    break;
                }
                buf.extend_from_slice(&chunk[..n]);
            }
        }
    }
    Ok(buf)
}

pub(crate) fn decode_platform_bytes(bytes: &[u8]) -> String {
    if bytes.is_empty() {
        return String::new();
    }
    if bytes.is_ascii() {
        return String::from_utf8_lossy(bytes).into_owned();
    }
    #[cfg(windows)]
    {
        if let Some(s) = decode_windows_acp(bytes) {
            return s;
        }
    }
    String::from_utf8_lossy(bytes).into_owned()
}

#[cfg(windows)]
fn decode_windows_acp(bytes: &[u8]) -> Option<String> {
    use windows::Win32::Globalization::{
        CP_ACP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS, MultiByteToWideChar,
    };

    if bytes.len() > i32::MAX as usize {
        return None;
    }
    // SAFETY: `bytes` is a valid non-empty byte slice; passing `None` queries the exact UTF-16 length.
    let needed =
        unsafe { MultiByteToWideChar(CP_ACP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0), bytes, None) };
    if needed <= 0 {
        return None;
    }
    let mut wide = vec![0u16; needed as usize];
    // SAFETY: `wide` has length `needed` matching the prior `MultiByteToWideChar` size query.
    let written = unsafe {
        MultiByteToWideChar(
            CP_ACP,
            MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0),
            bytes,
            Some(&mut wide),
        )
    };
    if written <= 0 {
        return None;
    }
    wide.truncate(written as usize);
    Some(String::from_utf16_lossy(&wide))
}

/// Verify that `extracted` and every intermediate ancestor inside `stage_root` is free of symlinks
/// and NTFS reparse points, and that the canonical path stays strictly inside `stage_root`.
pub fn verify_safe_extracted_file(stage_root: &Path, extracted: &Path) -> io::Result<()> {
    let stage_meta = std::fs::symlink_metadata(stage_root)?;
    if is_symlink_or_reparse(&stage_meta) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "Staging directory is a symlink or reparse point",
        ));
    }
    let rel = extracted.strip_prefix(stage_root).map_err(|_| {
        io::Error::new(
            io::ErrorKind::PermissionDenied,
            "Extracted path escapes staging directory",
        )
    })?;
    let mut cur = stage_root.to_path_buf();
    for comp in rel.components() {
        cur.push(comp);
        let meta = std::fs::symlink_metadata(&cur)?;
        if is_symlink_or_reparse(&meta) {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "Blocked symlink or reparse point inside extracted archive path",
            ));
        }
    }
    const MAX_EXTRACTED_MEMBER_BYTES: u64 = 2 * 1024 * 1024 * 1024;
    let file_meta = std::fs::symlink_metadata(extracted)?;
    if !file_meta.file_type().is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Extracted archive member is not a regular file",
        ));
    }
    if file_meta.len() > MAX_EXTRACTED_MEMBER_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Extracted archive member exceeds 2 GiB safety limit",
        ));
    }
    let canon_root = std::fs::canonicalize(stage_root)?;
    let canon_file = std::fs::canonicalize(extracted)?;
    if !canon_file.starts_with(&canon_root) || canon_file == canon_root {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "Canonical extracted path escapes staging directory",
        ));
    }
    Ok(())
}

fn is_symlink_or_reparse(meta: &std::fs::Metadata) -> bool {
    if meta.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0
    }
    #[cfg(not(windows))]
    {
        false
    }
}

pub(crate) fn atomic_publish_no_replace(src: &Path, dst: &Path) -> io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, ERROR_FILE_EXISTS};
        use windows::Win32::Storage::FileSystem::{MOVE_FILE_FLAGS, MoveFileExW};
        use windows::core::PCWSTR;

        let src_w: Vec<u16> = src.as_os_str().encode_wide().chain(Some(0)).collect();
        let dst_w: Vec<u16> = dst.as_os_str().encode_wide().chain(Some(0)).collect();
        // SAFETY: Both UTF-16 buffers are NUL-terminated and live across `MoveFileExW`.
        // Zero flags omit `MOVEFILE_REPLACE_EXISTING`, ensuring atomic fail-if-exists publish.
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
                    Err(io::Error::new(io::ErrorKind::AlreadyExists, err))
                } else {
                    Err(io::Error::from_raw_os_error(code as i32))
                }
            }
        }
    }
    #[cfg(not(windows))]
    {
        std::fs::hard_link(src, dst)?;
        let _ = std::fs::remove_file(src);
        Ok(())
    }
}

pub(crate) fn create_unique_dir(root: &Path, prefix: &str) -> io::Result<PathBuf> {
    let pid = std::process::id();
    for _ in 0..1024 {
        let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let candidate = root.join(format!("{prefix}-{pid}-{seq}-{nanos:x}"));
        match std::fs::create_dir(&candidate) {
            Ok(()) => return Ok(candidate),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "Could not allocate unique temporary directory",
    ))
}

pub(crate) struct TempDirGuard {
    path: PathBuf,
}

impl TempDirGuard {
    pub(crate) fn create_unique(root: &Path, prefix: &str) -> io::Result<Self> {
        Ok(Self {
            path: create_unique_dir(root, prefix)?,
        })
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

/// Safely extract a `.tar` member via pure-Rust `tar::extract_tar_member_to_file` into a fresh
/// staging directory, verify no symlink/reparse point escapes, and atomically publish it.
pub(crate) fn extract_pure_tar_member_to_temp(
    archive_path: &Path,
    clean: &str,
) -> io::Result<PathBuf> {
    let file_name = clean
        .rsplit('/')
        .next()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "Empty archive member name"))?;
    let root = std::env::temp_dir().join("rs-explorer-libarchive");
    std::fs::create_dir_all(&root)?;
    let stage = TempDirGuard::create_unique(&root, ".stage")?;
    let staged_file = stage.path().join(file_name);
    let found = super::tar::extract_tar_member_to_file(archive_path, clean, &staged_file)?;
    if !found {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!("TAR archive member not found: {clean}"),
        ));
    }
    verify_safe_extracted_file(stage.path(), &staged_file)?;
    let publish_dir = create_unique_dir(&root, "out")?;
    let published = publish_dir.join(file_name);
    if let Err(err) = atomic_publish_no_replace(&staged_file, &published) {
        let _ = std::fs::remove_dir_all(&publish_dir);
        return Err(err);
    }
    Ok(published)
}

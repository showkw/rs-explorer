//! Windows-native OTA installation, handle-locked zero-TOCTOU portable swap, cross-process
//! mutex, and verified post-OTA retiring-PID handoff & `.rs-explorer-ota.old` cleanup.

use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crate::ipc::win_sec::{has_reparse_point_in_chain, is_reparse_point_path};
use crate::updater::ota::{
    InstallLaunchOutcome, OtaError, OtaPackageKind, VerifiedOtaPackage, ensure_private_updates_root,
};
use crate::updater::ota_fs::{
    acquire_ota_install_lock, create_private_new_file, is_local_disk_path_clean, move_file_replace,
    open_locked_verified_file, verify_portable_target_dir_safe,
};
use crate::updater::sha256::{Sha256, ct_eq_hex};

/// CLI flag passed to a freshly swapped portable `rs-explorer.exe` (`--post-ota-wait=<pid>:<ft>`).
pub const POST_OTA_WAIT_ARG_PREFIX: &str = "--post-ota-wait=";

/// Dedicated suffix for the retiring portable executable moved aside during an atomic OTA swap.
pub const PORTABLE_BACKUP_SUFFIX: &str = ".rs-explorer-ota.old";

const PORTABLE_STAGING_SUFFIX: &str = ".rs-explorer-ota.new";

static PROCESS_INSTALL_LOCK: AtomicBool = AtomicBool::new(false);

/// Execution options controlling how the relaunched binary resumes after OTA installation.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct OtaInstallOptions {
    /// Preserve `--separate-process` mode on portable relaunch so it does not forward to another host.
    pub separate_process: bool,
}

#[cfg(windows)]
struct ProcessInstallGuard;

#[cfg(windows)]
impl ProcessInstallGuard {
    fn acquire() -> Result<Self, OtaError> {
        if PROCESS_INSTALL_LOCK.swap(true, Ordering::AcqRel) {
            return Err(OtaError::Launch(
                "An OTA installation is already in progress in this process".into(),
            ));
        }
        Ok(Self)
    }
}

#[cfg(windows)]
impl Drop for ProcessInstallGuard {
    fn drop(&mut self) {
        PROCESS_INSTALL_LOCK.store(false, Ordering::Release);
    }
}

fn append_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut os = OsString::from(path.as_os_str());
    os.push(suffix);
    PathBuf::from(os)
}

#[cfg(windows)]
fn remove_existing_regular_non_reparse(path: &Path) -> Result<(), OtaError> {
    if is_reparse_point_path(path) {
        return Err(OtaError::Launch(format!(
            "Refusing to touch reparse point: {}",
            path.display()
        )));
    }
    match fs::symlink_metadata(path) {
        Ok(meta) => {
            if !meta.file_type().is_file() {
                return Err(OtaError::Launch(format!(
                    "Refusing to replace non-regular filesystem entry: {}",
                    path.display()
                )));
            }
            fs::remove_file(path)
                .map_err(|e| OtaError::Launch(format!("Failed to clear stale OTA file: {e}")))
        }
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(OtaError::Launch(format!(
            "Failed to inspect sibling OTA path: {err}"
        ))),
    }
}

/// Re-verify `pkg` using a handle-locked pre-execution check (zero TOCTOU) and launch the
/// matching Windows installer or atomic portable `.exe` swap using default options.
pub fn launch_verified_ota_install(
    pkg: &VerifiedOtaPackage,
) -> Result<InstallLaunchOutcome, OtaError> {
    launch_verified_ota_install_with_options(pkg, OtaInstallOptions::default())
}

/// Re-verify `pkg` under process + cross-process locks and apply the verified Windows update.
#[cfg(windows)]
pub fn launch_verified_ota_install_with_options(
    pkg: &VerifiedOtaPackage,
    opts: OtaInstallOptions,
) -> Result<InstallLaunchOutcome, OtaError> {
    let _proc_guard = ProcessInstallGuard::acquire()?;

    let expected_ext = match pkg.kind {
        OtaPackageKind::SetupExe | OtaPackageKind::PortableExe => "exe",
        OtaPackageKind::Msi => "msi",
    };
    let actual_ext = pkg
        .file_path
        .extension()
        .and_then(OsStr::to_str)
        .unwrap_or("");
    if !actual_ext.eq_ignore_ascii_case(expected_ext) {
        return Err(OtaError::Launch(format!(
            "Unexpected OTA file extension '.{actual_ext}' (expected '.{expected_ext}')"
        )));
    }

    // Acquire cross-process exclusive install lock under our private updates directory.
    let updates_root = ensure_private_updates_root()?;
    let _cross_proc_lock = acquire_ota_install_lock(&updates_root.join("ota-install.lock"))?;

    // Handle-locked zero-TOCTOU verification: blocks concurrent writes/deletes, checks
    // `nNumberOfLinks == 1`, streams SHA-256 directly from the handle, and enforces private DACL.
    let (mut locked_pkg_file, _pkg_id) =
        open_locked_verified_file(&pkg.file_path, &pkg.expected_sha256, true)?;

    let system32 = crate::ipc::win_sec::windows_system32_dir()
        .ok_or_else(|| OtaError::Launch("Failed to resolve trusted Windows System32 dir".into()))?;

    match pkg.kind {
        OtaPackageKind::SetupExe => {
            let mut cmd = Command::new(&pkg.file_path);
            cmd.args([
                "/SILENT",
                "/SP-",
                "/CLOSEAPPLICATIONS",
                "/NORESTARTAPPLICATIONS",
                "/OTA_RELAUNCH",
            ]);
            if opts.separate_process {
                cmd.arg("/OTA_SEPARATE");
            }
            cmd.current_dir(&system32)
                .spawn()
                .map_err(|e| OtaError::Launch(format!("Failed to launch setup installer: {e}")))?;
            // Keep `locked_pkg_file` alive across `spawn()` so image cannot be swapped mid-load.
            drop(locked_pkg_file);
            Ok(InstallLaunchOutcome::InstallerLaunched)
        }
        OtaPackageKind::Msi => {
            let msiexec = system32.join("msiexec.exe");
            if is_reparse_point_path(&msiexec) || !msiexec.is_file() {
                return Err(OtaError::Launch(
                    "Trusted System32\\msiexec.exe is missing or unsafe".into(),
                ));
            }
            let mut cmd = Command::new(&msiexec);
            cmd.args([
                OsStr::new("/i"),
                pkg.file_path.as_os_str(),
                OsStr::new("/passive"),
                OsStr::new("OTA_RELAUNCH=1"),
            ]);
            if opts.separate_process {
                cmd.arg("OTA_SEPARATE=1");
            }
            cmd.current_dir(&system32)
                .spawn()
                .map_err(|e| OtaError::Launch(format!("Failed to launch msiexec.exe: {e}")))?;
            drop(locked_pkg_file);
            Ok(InstallLaunchOutcome::InstallerLaunched)
        }
        OtaPackageKind::PortableExe => {
            let current_exe = std::env::current_exe()
                .map_err(|e| OtaError::Launch(format!("Cannot resolve current executable: {e}")))?;
            if !is_local_disk_path_clean(&current_exe) || has_reparse_point_in_chain(&current_exe) {
                return Err(OtaError::Launch(
                    "Refusing portable swap on non-local or reparse-point executable path".into(),
                ));
            }
            let exe_dir = current_exe.parent().ok_or_else(|| {
                OtaError::Launch("Current executable has no parent directory".into())
            })?;
            verify_portable_target_dir_safe(exe_dir)?;

            let sibling_new = append_suffix(&current_exe, PORTABLE_STAGING_SUFFIX);
            let sibling_old = append_suffix(&current_exe, PORTABLE_BACKUP_SUFFIX);
            remove_existing_regular_non_reparse(&sibling_new)?;
            remove_existing_regular_non_reparse(&sibling_old)?;

            // Copy directly from the locked verified handle into a private CREATE_NEW file
            // (`FILE_FLAG_OPEN_REPARSE_POINT`, protected user-only DACL) while hashing on the fly.
            let copy_res = (|| -> Result<String, OtaError> {
                let mut dst = create_private_new_file(&sibling_new)?;
                let mut hasher = Sha256::new();
                let mut buf = [0u8; 65536];
                loop {
                    let n = locked_pkg_file
                        .read(&mut buf)
                        .map_err(|e| OtaError::Launch(format!("Read staged OTA failed: {e}")))?;
                    if n == 0 {
                        break;
                    }
                    dst.write_all(&buf[..n])
                        .map_err(|e| OtaError::Launch(format!("Write portable OTA failed: {e}")))?;
                    hasher.update(&buf[..n]);
                }
                dst.sync_all()
                    .map_err(|e| OtaError::Launch(format!("Flush portable OTA failed: {e}")))?;
                Ok(hasher.finalize_hex())
            })();
            drop(locked_pkg_file);

            let copied_hash = match copy_res {
                Ok(h) => h,
                Err(err) => {
                    let _ = fs::remove_file(&sibling_new);
                    return Err(err);
                }
            };
            if !ct_eq_hex(&copied_hash, &pkg.expected_sha256) {
                let _ = fs::remove_file(&sibling_new);
                return Err(OtaError::ChecksumMismatch {
                    expected: pkg.expected_sha256.clone(),
                    actual: copied_hash,
                });
            }

            // Record exact NTFS file identity of the verified `sibling_new` before atomic swap.
            let (verify_handle, expected_id) =
                match open_locked_verified_file(&sibling_new, &pkg.expected_sha256, true) {
                    Ok(ok) => ok,
                    Err(err) => {
                        let _ = fs::remove_file(&sibling_new);
                        return Err(err);
                    }
                };
            drop(verify_handle);

            // Atomic NTFS swap: rename running `.exe` -> `.rs-explorer-ota.old`, move new -> `.exe`.
            move_file_replace(&current_exe, &sibling_old)?;
            if let Err(swap_err) = move_file_replace(&sibling_new, &current_exe) {
                return match move_file_replace(&sibling_old, &current_exe) {
                    Ok(()) => {
                        let _ = fs::remove_file(&sibling_new);
                        Err(swap_err)
                    }
                    Err(rb_err) => Err(OtaError::Launch(format!(
                        "Portable swap failed ({swap_err}) AND rollback failed ({rb_err}); \
                         preserved original at '{}' and staged binary at '{}'",
                        sibling_old.display(),
                        sibling_new.display()
                    ))),
                };
            }

            // Lock the newly swapped `current_exe` (`FILE_SHARE_READ`) and confirm its NTFS file
            // identity matches `expected_id` right across `Command::spawn()` (zero TOCTOU!).
            let post_lock =
                match open_locked_verified_file(&current_exe, &pkg.expected_sha256, true) {
                    Ok((f, id)) if id == expected_id => f,
                    Ok((f, _)) => {
                        // MUST drop the FILE_SHARE_READ handle BEFORE MoveFileExW rollback!
                        drop(f);
                        return rollback_after_swap_failure(
                            &current_exe,
                            &sibling_old,
                            &sibling_new,
                            "Swapped executable identity changed unexpectedly before launch",
                        );
                    }
                    Err(err) => {
                        return rollback_after_swap_failure(
                            &current_exe,
                            &sibling_old,
                            &sibling_new,
                            &err.to_string(),
                        );
                    }
                };

            let mut cmd = Command::new(&current_exe);
            if let Some(ft) = current_process_creation_time() {
                cmd.arg(format!(
                    "{POST_OTA_WAIT_ARG_PREFIX}{}:{ft}",
                    std::process::id()
                ));
            }
            if opts.separate_process {
                cmd.arg("--separate-process");
            }
            let spawn_res = cmd.current_dir(&system32).spawn();
            drop(post_lock);

            if let Err(spawn_err) = spawn_res {
                return rollback_after_swap_failure(
                    &current_exe,
                    &sibling_old,
                    &sibling_new,
                    &format!("Failed to relaunch updated portable executable: {spawn_err}"),
                );
            }
            Ok(InstallLaunchOutcome::PortableSwappedAndRelaunched)
        }
    }
}

#[cfg(windows)]
fn rollback_after_swap_failure(
    current_exe: &Path,
    sibling_old: &Path,
    sibling_new: &Path,
    reason: &str,
) -> Result<InstallLaunchOutcome, OtaError> {
    let move_new_back = move_file_replace(current_exe, sibling_new);
    let restore_old = move_file_replace(sibling_old, current_exe);
    match (move_new_back, restore_old) {
        (Ok(()), Ok(())) => {
            let _ = fs::remove_file(sibling_new);
            Err(OtaError::Launch(format!(
                "{reason} (previous executable restored cleanly)"
            )))
        }
        (r1, r2) => Err(OtaError::Launch(format!(
            "{reason}; automatic rollback incomplete ({r1:?} / {r2:?}). \
             Preserved files at '{}' and '{}'",
            sibling_old.display(),
            sibling_new.display()
        ))),
    }
}

#[cfg(not(windows))]
pub fn launch_verified_ota_install_with_options(
    _pkg: &VerifiedOtaPackage,
    _opts: OtaInstallOptions,
) -> Result<InstallLaunchOutcome, OtaError> {
    Err(OtaError::UnsupportedPlatform(
        "OTA installation is only supported on Windows".into(),
    ))
}

/// Strictly invoked when launched with `--post-ota-wait=<pid>:<creation_ft>`: verifies the
/// retiring process's user/session/creation-time/image-name (matching exact current or backup
/// executable path), waits for it to exit cleanly, and removes `.rs-explorer-ota.old` ONLY when
/// verification succeeded AND the retiring process actually exited.
pub fn complete_post_ota_handoff(pid: u32, expected_creation_ft: u64) {
    let Ok(current_exe) = std::env::current_exe() else {
        return;
    };
    if !is_local_disk_path_clean(&current_exe) || has_reparse_point_in_chain(&current_exe) {
        return;
    }
    let backup = append_suffix(&current_exe, PORTABLE_BACKUP_SUFFIX);
    let outcome = verify_and_wait_for_retiring_pid(
        pid,
        expected_creation_ft,
        &current_exe,
        &backup,
        Duration::from_secs(10),
    );
    if outcome == RetiringWaitOutcome::Exited
        && !is_reparse_point_path(&backup)
        && fs::symlink_metadata(&backup).is_ok_and(|m| m.file_type().is_file())
    {
        let _ = fs::remove_file(&backup);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RetiringWaitOutcome {
    Exited,
    TimedOut,
    InvalidOrMismatch,
}

#[cfg(windows)]
fn filetime_to_u64(ft: windows::Win32::Foundation::FILETIME) -> u64 {
    (u64::from(ft.dwHighDateTime) << 32) | u64::from(ft.dwLowDateTime)
}

#[cfg(windows)]
fn current_process_creation_time() -> Option<u64> {
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};

    let (mut create, mut exit, mut kernel, mut user) = (
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
    );
    // SAFETY: Queries current process timestamps into stack structs.
    unsafe {
        GetProcessTimes(
            GetCurrentProcess(),
            &mut create,
            &mut exit,
            &mut kernel,
            &mut user,
        )
    }
    .ok()?;
    let v = filetime_to_u64(create);
    (v > 0).then_some(v)
}

#[cfg(windows)]
fn normalize_image_for_compare(p: &Path) -> String {
    p.to_string_lossy()
        .trim()
        .trim_start_matches(r"\\?\")
        .to_ascii_lowercase()
}

#[cfg(windows)]
fn verify_and_wait_for_retiring_pid(
    pid: u32,
    expected_creation_ft: u64,
    expected_exe: &Path,
    expected_backup: &Path,
    timeout: Duration,
) -> RetiringWaitOutcome {
    use crate::ipc::win_sec::{current_token_sid_and_session, verify_pid_same_user_and_session};
    use windows::Win32::Foundation::{
        CloseHandle, ERROR_INVALID_PARAMETER, FILETIME, GetLastError, HANDLE, WAIT_OBJECT_0,
        WAIT_TIMEOUT,
    };
    use windows::Win32::System::Threading::{
        GetProcessTimes, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
        PROCESS_SYNCHRONIZE, QueryFullProcessImageNameW, WaitForSingleObject,
    };
    use windows_core::PWSTR;

    struct ProcGuard(HANDLE);
    impl Drop for ProcGuard {
        fn drop(&mut self) {
            if !self.0.is_invalid() {
                // SAFETY: Closes owned process handle returned by `OpenProcess`.
                let _ = unsafe { CloseHandle(self.0) };
            }
        }
    }

    if pid == 0 || pid == std::process::id() || expected_creation_ft == 0 {
        return RetiringWaitOutcome::InvalidOrMismatch;
    }
    // SAFETY: Requests wait + limited query rights on retiring PID; closed via `ProcGuard`.
    let handle = match unsafe {
        OpenProcess(
            PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION,
            false,
            pid,
        )
    } {
        Ok(h) if !h.is_invalid() => h,
        _ => {
            // SAFETY: Immediate Win32 error check after failed `OpenProcess`.
            return if unsafe { GetLastError() } == ERROR_INVALID_PARAMETER {
                RetiringWaitOutcome::Exited
            } else {
                RetiringWaitOutcome::InvalidOrMismatch
            };
        }
    };
    let guard = ProcGuard(handle);

    let (my_sid, my_session) = current_token_sid_and_session();
    if my_sid.is_empty() || !verify_pid_same_user_and_session(pid, &my_sid, my_session) {
        return RetiringWaitOutcome::InvalidOrMismatch;
    }

    let (mut create, mut exit, mut kernel, mut user) = (
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
    );
    // SAFETY: `guard.0` has `PROCESS_QUERY_LIMITED_INFORMATION`.
    if unsafe { GetProcessTimes(guard.0, &mut create, &mut exit, &mut kernel, &mut user) }.is_err()
        || filetime_to_u64(create) != expected_creation_ft
    {
        return RetiringWaitOutcome::InvalidOrMismatch;
    }

    let mut name_buf = vec![0u16; 1024];
    let mut name_len = name_buf.len() as u32;
    // SAFETY: `name_buf` is writable for `name_len` UTF-16 code units.
    if unsafe {
        QueryFullProcessImageNameW(
            guard.0,
            PROCESS_NAME_WIN32,
            PWSTR(name_buf.as_mut_ptr()),
            &mut name_len,
        )
    }
    .is_err()
    {
        return RetiringWaitOutcome::InvalidOrMismatch;
    }
    let image = normalize_image_for_compare(Path::new(&String::from_utf16_lossy(
        &name_buf[..name_len as usize],
    )));
    if image != normalize_image_for_compare(expected_exe)
        && image != normalize_image_for_compare(expected_backup)
    {
        return RetiringWaitOutcome::InvalidOrMismatch;
    }

    let ms = timeout.as_millis().min(10_000) as u32;
    // SAFETY: `guard.0` has `PROCESS_SYNCHRONIZE` and passed identity + creation-time checks.
    let wait = unsafe { WaitForSingleObject(guard.0, ms) };
    if wait == WAIT_OBJECT_0 {
        RetiringWaitOutcome::Exited
    } else if wait == WAIT_TIMEOUT {
        RetiringWaitOutcome::TimedOut
    } else {
        RetiringWaitOutcome::InvalidOrMismatch
    }
}

#[cfg(not(windows))]
fn verify_and_wait_for_retiring_pid(
    _pid: u32,
    _expected_creation_ft: u64,
    _expected_exe: &Path,
    _expected_backup: &Path,
    _timeout: Duration,
) -> RetiringWaitOutcome {
    RetiringWaitOutcome::InvalidOrMismatch
}

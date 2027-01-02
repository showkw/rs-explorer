//! Pure-Rust OTA release asset selector, validator, and SHA-256 verified downloader (zero `unsafe`).
//!
//! Security invariants enforced fail-closed:
//! - Strict SemVer anti-rollback (`release.version > current_version`) before any download.
//! - Exact cross-release binding: asset filename and URL MUST bind to `release.tag_name`.
//! - `SHA256SUMS.txt` manifest is MANDATORY and bound to the exact same `release.tag_name`.
//! - Trusted `SHGetKnownFolderPath(FOLDERID_LocalAppData)` staging dir with protected DACLs.
//! - Exclusive `CREATE_NEW` + `FILE_FLAG_OPEN_REPARSE_POINT` `.part` creation, handle-locked
//!   reuse verification, constant-time SHA-256 check, and atomic cleanup on error/cancel.

use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use crate::ipc::win_sec::{
    create_private_directory, has_reparse_point_in_chain, is_reparse_point_path,
};
use crate::updater::ota_fs::{
    create_private_new_file, move_file_replace, open_locked_verified_file, read_hkcu_install_dirs,
    trusted_local_appdata_dir,
};
use crate::updater::sha256::{ct_eq_hex, parse_sha256sums};
use crate::updater::winhttp::{WinHttpDownloadError, https_download_stream, https_download_text};
use crate::updater::{ReleaseInfo, SemVer, parse_semver};

/// Strict URL prefix required on every downloadable GitHub Release asset.
pub const ALLOWED_ASSET_DOWNLOAD_PREFIX: &str =
    "https://github.com/showkw/rs-explorer/releases/download/";

/// Hard cap on `SHA256SUMS.txt` manifest size (64 KiB).
pub const MAX_CHECKSUMS_BYTES: u64 = 64 * 1024;

/// Hard cap on a single downloadable Windows installer or portable executable (128 MiB).
pub const MAX_OTA_ASSET_BYTES: u64 = 128 * 1024 * 1024;

static CACHED_INSTALL_MODE: OnceLock<InstallMode> = OnceLock::new();
static PART_FILE_SEQ: AtomicU64 = AtomicU64::new(1);

/// Distinct OTA pipeline errors surfaced cleanly to the UI and logs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OtaError {
    Cancelled,
    UnsupportedPlatform(String),
    InvalidRelease(String),
    Network(String),
    ChecksumMismatch { expected: String, actual: String },
    Storage(String),
    Launch(String),
}

impl fmt::Display for OtaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cancelled => write!(f, "OTA download cancelled"),
            Self::UnsupportedPlatform(msg)
            | Self::InvalidRelease(msg)
            | Self::Network(msg)
            | Self::Storage(msg)
            | Self::Launch(msg) => write!(f, "{msg}"),
            Self::ChecksumMismatch { expected, actual } => {
                write!(
                    f,
                    "SHA-256 verification failed (expected {expected}, got {actual})"
                )
            }
        }
    }
}

impl std::error::Error for OtaError {}

/// Verified downloadable asset entry parsed from a GitHub Release payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseAsset {
    pub name: String,
    pub download_url: String,
    pub size: u64,
}

/// Supported Windows OTA package formats shipped on GitHub Releases.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OtaPackageKind {
    SetupExe,
    Msi,
    PortableExe,
}

/// Detected installation mode of the currently running `rs-explorer.exe`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallMode {
    SetupExe,
    Msi,
    Portable,
}

/// Fully downloaded and SHA-256 verified OTA artifact ready for user-confirmed installation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedOtaPackage {
    pub tag_name: String,
    pub version: SemVer,
    pub asset_name: String,
    pub kind: OtaPackageKind,
    pub file_path: PathBuf,
    pub expected_sha256: String,
    pub size_bytes: u64,
}

/// Streaming download progress reported to UI subscribers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OtaDownloadProgress {
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
}

/// Result of launching a verified OTA update after explicit user confirmation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallLaunchOutcome {
    /// Launched verified Inno Setup `.exe` or Windows Installer `msiexec /i <msi>`.
    InstallerLaunched,
    /// Atomically swapped the running portable `.exe` and spawned the new version.
    PortableSwappedAndRelaunched,
}

/// Architecture suffix matching CI release artifacts (`"x64"` or `"arm64"`).
#[must_use]
pub const fn current_arch_tag() -> &'static str {
    #[cfg(target_arch = "aarch64")]
    {
        "arm64"
    }
    #[cfg(not(target_arch = "aarch64"))]
    {
        "x64"
    }
}

/// Validate a GitHub Release asset download URL against [`ALLOWED_ASSET_DOWNLOAD_PREFIX`].
pub fn validate_official_asset_url(url: &str) -> Result<String, String> {
    let trimmed = url.trim();
    let suffix = trimmed
        .strip_prefix(ALLOWED_ASSET_DOWNLOAD_PREFIX)
        .ok_or_else(|| {
            format!(
                "Rejected untrusted asset URL (must start with {ALLOWED_ASSET_DOWNLOAD_PREFIX}): {trimmed}"
            )
        })?;
    if suffix.is_empty() {
        return Err("Rejected asset URL missing path suffix".to_string());
    }
    if trimmed.chars().any(|c| {
        c.is_control()
            || c.is_whitespace()
            || matches!(c, '\\' | '@' | '?' | '#' | '<' | '>' | '"' | '\'' | '`')
    }) {
        return Err("Rejected asset URL containing forbidden characters".to_string());
    }
    if suffix
        .split('/')
        .any(|seg| seg == ".." || seg.to_ascii_lowercase().contains("%2e"))
    {
        return Err("Rejected asset URL containing path traversal segment".to_string());
    }
    Ok(trimmed.to_string())
}

/// Enforce exact cross-release URL binding so an API payload cannot mix a newer `tag_name` with
/// an older vulnerable release's asset or `SHA256SUMS.txt`.
pub fn validate_release_asset_binding(
    release_tag: &str,
    asset: &ReleaseAsset,
) -> Result<(), OtaError> {
    let expected = format!(
        "{ALLOWED_ASSET_DOWNLOAD_PREFIX}{}/{}",
        release_tag.trim(),
        asset.name.trim()
    );
    if asset.download_url.trim() != expected {
        return Err(OtaError::InvalidRelease(format!(
            "Cross-release asset URL mismatch for '{}' (expected {expected})",
            asset.name
        )));
    }
    Ok(())
}

/// Return `true` iff `name` is a single safe ASCII filename with no separators, traversal, or
/// reserved Windows device names.
#[must_use]
pub fn is_safe_asset_filename(name: &str) -> bool {
    let trimmed = name.trim();
    if trimmed.is_empty()
        || trimmed.len() > 128
        || trimmed != name
        || trimmed.starts_with('.')
        || trimmed.ends_with('.')
        || trimmed.ends_with(' ')
        || trimmed.contains("..")
    {
        return false;
    }
    if !trimmed
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
    {
        return false;
    }
    let stem = trimmed.split('.').next().unwrap_or("").to_ascii_uppercase();
    !matches!(
        stem.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    )
}

/// Sanitize a verified SemVer release tag into a single safe directory component.
pub fn sanitize_tag_dir_name(tag: &str) -> Result<String, OtaError> {
    let trimmed = tag.trim();
    if parse_semver(trimmed).is_none() || trimmed.len() > 64 || !is_safe_asset_filename(trimmed) {
        return Err(OtaError::InvalidRelease(format!(
            "Unsafe release tag directory name: '{trimmed}'"
        )));
    }
    Ok(trimmed.to_string())
}

fn normalize_dir_for_compare(dir: &Path) -> String {
    dir.to_string_lossy()
        .trim()
        .trim_end_matches(['\\', '/'])
        .to_ascii_lowercase()
}

/// Pure install-mode classifier comparing `exe_path.parent()` against isolated MSI & Setup
/// installation directory markers (no brittle `unins000.exe` heuristics).
#[must_use]
pub fn detect_install_mode_with_dirs(
    exe_path: &Path,
    msi_dir: Option<&Path>,
    setup_dir: Option<&Path>,
) -> InstallMode {
    let Some(exe_dir) = exe_path.parent() else {
        return InstallMode::Portable;
    };
    let cur = normalize_dir_for_compare(exe_dir);
    if msi_dir.is_some_and(|d| normalize_dir_for_compare(d) == cur) {
        return InstallMode::Msi;
    }
    if setup_dir.is_some_and(|d| normalize_dir_for_compare(d) == cur) {
        return InstallMode::SetupExe;
    }
    InstallMode::Portable
}

/// Detect the installation mode of the currently running executable (call off the UI thread).
#[must_use]
pub fn detect_current_install_mode() -> InstallMode {
    *CACHED_INSTALL_MODE.get_or_init(|| {
        let Ok(exe) = std::env::current_exe() else {
            return InstallMode::Portable;
        };
        let (msi_dir, setup_dir) = read_hkcu_install_dirs();
        detect_install_mode_with_dirs(&exe, msi_dir.as_deref(), setup_dir.as_deref())
    })
}

/// Return the cached install mode without performing ANY registry or filesystem syscalls
/// (safe for GPUI render frames; returns `None` until pre-warmed off-thread).
#[must_use]
pub fn cached_install_mode() -> Option<InstallMode> {
    CACHED_INSTALL_MODE.get().copied()
}

/// Select the unique OTA asset strictly bound to `(release_tag, arch, mode)`.
///
/// Enforces exact filename (`rs-explorer-{tag}-{arch}{suffix}`) AND exact download URL binding
/// so a tampered release payload can never substitute an older release's binary.
#[must_use]
pub fn select_ota_asset<'a>(
    assets: &'a [ReleaseAsset],
    release_tag: &str,
    arch: &str,
    mode: InstallMode,
) -> Option<(&'a ReleaseAsset, OtaPackageKind)> {
    let arch_low = arch.to_ascii_lowercase();
    let tag = release_tag.trim();
    let (suffix, kind) = match mode {
        InstallMode::SetupExe => (format!("-{arch_low}-setup.exe"), OtaPackageKind::SetupExe),
        InstallMode::Msi => (format!("-{arch_low}.msi"), OtaPackageKind::Msi),
        InstallMode::Portable => (
            format!("-{arch_low}-portable.exe"),
            OtaPackageKind::PortableExe,
        ),
    };
    let expected_name = format!("rs-explorer-{tag}{suffix}");
    let mut matched: Option<&'a ReleaseAsset> = None;
    for asset in assets {
        if asset.name.eq_ignore_ascii_case(&expected_name)
            && validate_release_asset_binding(tag, asset).is_ok()
        {
            if matched.is_some() {
                return None;
            }
            matched = Some(asset);
        }
    }
    matched.map(|a| (a, kind))
}

/// Locate the unique `SHA256SUMS.txt` manifest strictly bound to `release_tag`.
#[must_use]
pub fn find_checksums_asset<'a>(
    assets: &'a [ReleaseAsset],
    release_tag: &str,
) -> Option<&'a ReleaseAsset> {
    let tag = release_tag.trim();
    let mut found: Option<&'a ReleaseAsset> = None;
    for asset in assets {
        if asset.name.eq_ignore_ascii_case("SHA256SUMS.txt")
            && validate_release_asset_binding(tag, asset).is_ok()
        {
            if found.is_some() {
                return None;
            }
            found = Some(asset);
        }
    }
    found
}

pub(crate) fn ensure_private_updates_root() -> Result<PathBuf, OtaError> {
    let local_appdata = trusted_local_appdata_dir()?;
    let app_dir = local_appdata.join("rs-explorer");
    if fs::symlink_metadata(&app_dir).is_err() {
        fs::create_dir_all(&app_dir)
            .map_err(|e| OtaError::Storage(format!("Failed to create app data dir: {e}")))?;
    }
    if has_reparse_point_in_chain(&app_dir) {
        return Err(OtaError::Storage(
            "Refusing to use reparse point under LocalAppData\\rs-explorer".into(),
        ));
    }
    let updates_root = app_dir.join("updates");
    create_private_directory(&updates_root)
        .map_err(|e| OtaError::Storage(format!("Failed to secure updates dir: {e}")))?;
    Ok(updates_root)
}

fn prepare_private_staging_dir(tag_dir: &str) -> Result<PathBuf, OtaError> {
    let updates_root = ensure_private_updates_root()?;
    let stage_dir = updates_root.join(tag_dir);
    create_private_directory(&stage_dir)
        .map_err(|e| OtaError::Storage(format!("Failed to secure release staging dir: {e}")))?;
    Ok(stage_dir)
}

fn map_download_err(err: WinHttpDownloadError) -> OtaError {
    match err {
        WinHttpDownloadError::Cancelled => OtaError::Cancelled,
        WinHttpDownloadError::Network(msg) => OtaError::Network(msg),
        WinHttpDownloadError::Io(msg) => OtaError::Storage(msg),
    }
}

/// Download and SHA-256 verify the matching Windows OTA package for `release`.
pub fn download_and_verify_ota_package<F>(
    current_version: &str,
    release: &ReleaseInfo,
    cancelled: &AtomicBool,
    mut on_progress: F,
) -> Result<VerifiedOtaPackage, OtaError>
where
    F: FnMut(OtaDownloadProgress),
{
    let cur = parse_semver(current_version).ok_or_else(|| {
        OtaError::InvalidRelease(format!("Invalid current version: '{current_version}'"))
    })?;
    if release.version <= cur {
        return Err(OtaError::InvalidRelease(format!(
            "Anti-rollback rejected release {} (current {cur})",
            release.version
        )));
    }

    let arch = current_arch_tag();
    let mode = detect_current_install_mode();
    let (asset, kind) = select_ota_asset(&release.assets, &release.tag_name, arch, mode)
        .ok_or_else(|| {
            OtaError::UnsupportedPlatform(format!(
                "No matching {arch} {mode:?} asset bound to release {}",
                release.tag_name
            ))
        })?;
    let checksums_asset =
        find_checksums_asset(&release.assets, &release.tag_name).ok_or_else(|| {
            OtaError::InvalidRelease(format!(
                "Release {} is missing mandatory SHA256SUMS.txt manifest",
                release.tag_name
            ))
        })?;

    if !is_safe_asset_filename(&asset.name) {
        return Err(OtaError::InvalidRelease(format!(
            "Rejected unsafe asset filename: '{}'",
            asset.name
        )));
    }
    let asset_url =
        validate_official_asset_url(&asset.download_url).map_err(OtaError::InvalidRelease)?;
    let checksums_url = validate_official_asset_url(&checksums_asset.download_url)
        .map_err(OtaError::InvalidRelease)?;
    validate_release_asset_binding(&release.tag_name, asset)?;
    validate_release_asset_binding(&release.tag_name, checksums_asset)?;
    if asset.size > MAX_OTA_ASSET_BYTES {
        return Err(OtaError::InvalidRelease(format!(
            "Asset {} size ({}) exceeds {MAX_OTA_ASSET_BYTES}-byte limit",
            asset.name, asset.size
        )));
    }

    let manifest_text = https_download_text(
        &checksums_url,
        current_version,
        MAX_CHECKSUMS_BYTES,
        cancelled,
    )
    .map_err(map_download_err)?;
    let expected_sha256 = parse_sha256sums(&manifest_text, &asset.name).ok_or_else(|| {
        OtaError::InvalidRelease(format!(
            "SHA256SUMS.txt lacks a unique valid SHA-256 entry for '{}'",
            asset.name
        ))
    })?;

    let tag_dir = sanitize_tag_dir_name(&release.tag_name)?;
    let stage_dir = prepare_private_staging_dir(&tag_dir)?;
    let final_path = stage_dir.join(&asset.name);

    // Check symlink_metadata directly (never `Path::exists()`, which misses dangling symlinks!).
    if is_reparse_point_path(&final_path) {
        return Err(OtaError::Storage(
            "Refusing to touch reparse point in OTA staging directory".into(),
        ));
    }
    if fs::symlink_metadata(&final_path).is_ok()
        && let Ok((file, _)) = open_locked_verified_file(&final_path, &expected_sha256, true)
        && let Ok(meta) = file.metadata()
    {
        let len = meta.len();
        on_progress(OtaDownloadProgress {
            downloaded_bytes: len,
            total_bytes: Some(len),
        });
        return Ok(VerifiedOtaPackage {
            tag_name: release.tag_name.clone(),
            version: release.version.clone(),
            asset_name: asset.name.clone(),
            kind,
            file_path: final_path,
            expected_sha256,
            size_bytes: len,
        });
    }

    let seq = PART_FILE_SEQ.fetch_add(1, Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let part_path = stage_dir.join(format!(
        "{}.{}.{seq}.{nanos}.part",
        asset.name,
        std::process::id()
    ));
    let mut part_file = create_private_new_file(&part_path)?;

    let download_res = https_download_stream(
        &asset_url,
        current_version,
        MAX_OTA_ASSET_BYTES,
        &mut part_file,
        cancelled,
        |downloaded_bytes, total_bytes| {
            on_progress(OtaDownloadProgress {
                downloaded_bytes,
                total_bytes: total_bytes.or_else(|| (asset.size > 0).then_some(asset.size)),
            });
        },
    );

    let outcome = match download_res {
        Ok(ok) => ok,
        Err(err) => {
            drop(part_file);
            let _ = fs::remove_file(&part_path);
            return Err(map_download_err(err));
        }
    };

    if let Err(err) = part_file.sync_all() {
        drop(part_file);
        let _ = fs::remove_file(&part_path);
        return Err(OtaError::Storage(format!(
            "Failed to flush staged update file: {err}"
        )));
    }
    drop(part_file);

    if !ct_eq_hex(&outcome.sha256_hex, &expected_sha256) {
        let _ = fs::remove_file(&part_path);
        return Err(OtaError::ChecksumMismatch {
            expected: expected_sha256,
            actual: outcome.sha256_hex,
        });
    }

    if has_reparse_point_in_chain(&part_path) || is_reparse_point_path(&final_path) {
        let _ = fs::remove_file(&part_path);
        return Err(OtaError::Storage(
            "Detected reparse point during OTA file finalization".into(),
        ));
    }

    if let Err(err) = move_file_replace(&part_path, &final_path) {
        let _ = fs::remove_file(&part_path);
        return Err(err);
    }

    Ok(VerifiedOtaPackage {
        tag_name: release.tag_name.clone(),
        version: release.version.clone(),
        asset_name: asset.name.clone(),
        kind,
        file_path: final_path,
        expected_sha256,
        size_bytes: outcome.bytes_written,
    })
}

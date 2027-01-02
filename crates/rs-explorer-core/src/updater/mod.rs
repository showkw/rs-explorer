//! Zero-telemetry GitHub Releases update checker and SHA-256 verified OTA engine.
//!
//! Network requests strictly target the official repository (`showkw/rs-explorer`) over TLS 1.2+
//! with explicit host allowlists on every redirect hop, mandatory `SHA256SUMS.txt` verification,
//! and zero user/host telemetry.

mod ota;
mod ota_apply;
mod ota_fs;
pub mod sha256;
mod winhttp;
#[cfg(windows)]
mod winhttp_ffi;
mod winhttp_url;

#[cfg(test)]
mod tests;

pub use ota::{
    ALLOWED_ASSET_DOWNLOAD_PREFIX, InstallLaunchOutcome, InstallMode, MAX_CHECKSUMS_BYTES,
    MAX_OTA_ASSET_BYTES, OtaDownloadProgress, OtaError, OtaPackageKind, ReleaseAsset,
    VerifiedOtaPackage, cached_install_mode, current_arch_tag, detect_current_install_mode,
    detect_install_mode_with_dirs, download_and_verify_ota_package, find_checksums_asset,
    is_safe_asset_filename, sanitize_tag_dir_name, select_ota_asset, validate_official_asset_url,
    validate_release_asset_binding,
};
pub use ota_apply::{
    OtaInstallOptions, PORTABLE_BACKUP_SUFFIX, POST_OTA_WAIT_ARG_PREFIX, complete_post_ota_handoff,
    launch_verified_ota_install, launch_verified_ota_install_with_options,
};
pub use ota_fs::is_local_disk_path_clean;
pub use winhttp::ALLOWED_DOWNLOAD_HOSTS;

/// Return `true` iff `url` is a valid HTTPS URL pointing strictly to an allowlisted GitHub host.
#[must_use]
pub fn is_allowed_download_url(url: &str) -> bool {
    winhttp::parse_allowed_https_url(url).is_ok()
}

use serde::Deserialize;
use std::cmp::Ordering;
use std::fmt;

/// Official GitHub API host for release discovery.
pub const GITHUB_API_HOST: &str = "api.github.com";

/// Official GitHub Releases latest endpoint path for `rs-explorer`.
pub const GITHUB_LATEST_RELEASE_PATH: &str = "/repos/showkw/rs-explorer/releases/latest";

/// Strict URL prefix required on every parsed release `html_url` to block domain spoofing.
pub const ALLOWED_RELEASE_URL_PREFIX: &str = "https://github.com/showkw/rs-explorer/";

/// Maximum UTF-8 byte length kept for release summary notes.
const MAX_SUMMARY_BYTES: usize = 4096;

/// Semantic Version (`major.minor.patch[-pre]`) implementing SemVer 2.0.0 precedence.
///
/// Pre-release versions strictly have lower precedence than their matching stable release
/// (`0.2.0 > 0.2.0-rc.1 > 0.1.9`), and numeric pre-release identifiers compare numerically
/// (`0.2.0-rc.10 > 0.2.0-rc.2`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SemVer {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    pub pre: Option<String>,
}

impl fmt::Display for SemVer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)?;
        if let Some(pre) = &self.pre {
            write!(f, "-{pre}")?;
        }
        Ok(())
    }
}

impl PartialOrd for SemVer {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for SemVer {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.major, self.minor, self.patch)
            .cmp(&(other.major, other.minor, other.patch))
            .then_with(|| compare_prerelease(self.pre.as_deref(), other.pre.as_deref()))
    }
}

/// Returns `true` for canonical non-negative SemVer numeric identifiers (no leading zeros except `"0"`).
fn is_canonical_numeric_id(id: &str) -> bool {
    !id.is_empty()
        && id.bytes().all(|b| b.is_ascii_digit())
        && (id.len() == 1 || !id.starts_with('0'))
}

/// Compare two SemVer 2.0.0 pre-release strings. `None` (stable) > `Some(_)` (pre-release).
fn compare_prerelease(a: Option<&str>, b: Option<&str>) -> Ordering {
    match (a, b) {
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Greater,
        (Some(_), None) => Ordering::Less,
        (Some(lhs), Some(rhs)) => {
            let mut li = lhs.split('.');
            let mut ri = rhs.split('.');
            loop {
                match (li.next(), ri.next()) {
                    (None, None) => return Ordering::Equal,
                    (None, Some(_)) => return Ordering::Less,
                    (Some(_), None) => return Ordering::Greater,
                    (Some(a_id), Some(b_id)) => {
                        let a_num = is_canonical_numeric_id(a_id);
                        let b_num = is_canonical_numeric_id(b_id);
                        let ord = match (a_num, b_num) {
                            // Canonical numeric identifiers have no leading zeros, so length then
                            // ASCII comparison equals arbitrary-precision integer comparison.
                            (true, true) => {
                                a_id.len().cmp(&b_id.len()).then_with(|| a_id.cmp(b_id))
                            }
                            // SemVer 2.0.0 §11.4.3: numeric identifiers always have lower precedence
                            // than non-numeric identifiers.
                            (true, false) => Ordering::Less,
                            (false, true) => Ordering::Greater,
                            (false, false) => a_id.cmp(b_id),
                        };
                        if ord != Ordering::Equal {
                            return ord;
                        }
                    }
                }
            }
        }
    }
}

/// Parse a SemVer 2.0.0 version string with optional leading `v`/`V` prefix and `+build` metadata.
///
/// Build metadata (`+...`) is validated and ignored for version precedence per SemVer 2.0.0 §10.
#[must_use]
pub fn parse_semver(raw: &str) -> Option<SemVer> {
    let trimmed = raw.trim();
    let without_v = trimmed
        .strip_prefix('v')
        .or_else(|| trimmed.strip_prefix('V'))
        .unwrap_or(trimmed);

    // Strip and validate optional `+build` metadata suffix.
    let before_build = match without_v.split_once('+') {
        Some((head, build)) => {
            if build.is_empty()
                || build.split('.').any(|seg| {
                    seg.is_empty() || !seg.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                })
            {
                return None;
            }
            head
        }
        None => without_v,
    };

    let (core, pre_opt) = match before_build.split_once('-') {
        Some((c, p)) => (c, Some(p)),
        None => (before_build, None),
    };

    let mut parts = core.split('.');
    let major_s = parts.next()?;
    let minor_s = parts.next()?;
    let patch_s = parts.next()?;
    if parts.next().is_some() {
        return None;
    }

    if !is_canonical_numeric_id(major_s)
        || !is_canonical_numeric_id(minor_s)
        || !is_canonical_numeric_id(patch_s)
    {
        return None;
    }

    let major = major_s.parse::<u64>().ok()?;
    let minor = minor_s.parse::<u64>().ok()?;
    let patch = patch_s.parse::<u64>().ok()?;

    let pre = match pre_opt {
        None => None,
        Some(pre_str) => {
            if pre_str.is_empty() {
                return None;
            }
            for id in pre_str.split('.') {
                if id.is_empty() || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
                    return None;
                }
                // SemVer 2.0.0 §9: numeric pre-release identifiers MUST NOT include leading zeros.
                if id.bytes().all(|b| b.is_ascii_digit()) && id.len() > 1 && id.starts_with('0') {
                    return None;
                }
            }
            Some(pre_str.to_string())
        }
    };

    Some(SemVer {
        major,
        minor,
        patch,
        pre,
    })
}

/// Return `true` iff both version strings parse as valid SemVer and `latest > current`.
#[must_use]
pub fn is_newer_version(current: &str, latest: &str) -> bool {
    match (parse_semver(current), parse_semver(latest)) {
        (Some(cur), Some(lat)) => lat > cur,
        _ => false,
    }
}

/// Verified metadata extracted from a GitHub Releases API JSON payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseInfo {
    pub tag_name: String,
    pub version: SemVer,
    pub html_url: String,
    pub published_at: Option<String>,
    pub summary: String,
    pub assets: Vec<ReleaseAsset>,
}

/// Outcome of a manual GitHub Releases update check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateCheckResult {
    /// Current version is equal to or newer than the latest published release.
    UpToDate { current: String, latest: String },
    /// A strictly newer official release is available on GitHub.
    UpdateAvailable(ReleaseInfo),
    /// The repository has no published releases yet (HTTP 404).
    NoReleasesYet,
}

#[derive(Debug, Deserialize)]
struct GitHubAssetDto {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
}

#[derive(Debug, Deserialize)]
struct GitHubReleaseDto {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    published_at: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    assets: Vec<GitHubAssetDto>,
}

/// Validate that `url` strictly belongs to `https://github.com/showkw/rs-explorer/` with no
/// traversal segments, whitespace, control characters, or authority spoofing characters.
fn validate_official_release_url(url: &str) -> Result<String, String> {
    let trimmed = url.trim();
    let suffix = trimmed.strip_prefix(ALLOWED_RELEASE_URL_PREFIX).ok_or_else(|| {
        format!(
            "Rejected untrusted release URL (must start with {ALLOWED_RELEASE_URL_PREFIX}): {trimmed}"
        )
    })?;

    if suffix.is_empty() {
        return Err("Rejected release URL missing path suffix".to_string());
    }
    if trimmed.chars().any(|c| {
        c.is_control()
            || c.is_whitespace()
            || matches!(c, '\\' | '@' | '?' | '#' | '<' | '>' | '"' | '\'' | '`')
    }) {
        return Err("Rejected release URL containing forbidden characters".to_string());
    }
    if suffix
        .split('/')
        .any(|seg| seg == ".." || seg.to_ascii_lowercase().contains("%2e"))
    {
        return Err("Rejected release URL containing path traversal segment".to_string());
    }
    Ok(trimmed.to_string())
}

/// Normalize line endings and cap summary text on a valid UTF-8 char boundary.
fn sanitize_summary(body: Option<&str>, fallback_name: Option<&str>) -> String {
    let raw = body
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| fallback_name.map(str::trim).filter(|s| !s.is_empty()))
        .unwrap_or("");

    let normalized = raw.replace("\r\n", "\n");
    if normalized.len() <= MAX_SUMMARY_BYTES {
        return normalized;
    }
    let mut end = MAX_SUMMARY_BYTES;
    while end > 0 && !normalized.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}...", &normalized[..end])
}

/// Parse and security-validate a GitHub Releases API JSON response into [`ReleaseInfo`].
///
/// Rejects draft releases, invalid SemVer tags, and any `html_url` not strictly under
/// `https://github.com/showkw/rs-explorer/`.
pub fn parse_github_release_json(json: &str) -> Result<ReleaseInfo, String> {
    let dto: GitHubReleaseDto = serde_json::from_str(json)
        .map_err(|err| format!("Failed to parse GitHub release JSON: {err}"))?;

    if dto.draft {
        return Err("Rejected unpublished draft release payload".to_string());
    }

    let tag_name = dto.tag_name.trim().to_string();
    let version = parse_semver(&tag_name)
        .ok_or_else(|| format!("Invalid SemVer tag in GitHub release: '{tag_name}'"))?;

    let html_url = validate_official_release_url(&dto.html_url)?;

    let published_at = dto
        .published_at
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let summary = sanitize_summary(dto.body.as_deref(), dto.name.as_deref());
    let mut assets = Vec::with_capacity(dto.assets.len());
    for raw_asset in dto.assets {
        let name = raw_asset.name.trim().to_string();
        if !is_safe_asset_filename(&name) {
            return Err(format!("Rejected unsafe release asset filename: '{name}'"));
        }
        let download_url = validate_official_asset_url(&raw_asset.browser_download_url)?;
        assets.push(ReleaseAsset {
            name,
            download_url,
            size: raw_asset.size,
        });
    }

    Ok(ReleaseInfo {
        tag_name,
        version,
        html_url,
        published_at,
        summary,
        assets,
    })
}

/// Evaluate a verified [`ReleaseInfo`] against `current_version` enforcing strict anti-rollback.
pub fn evaluate_release(
    current_version: &str,
    release: ReleaseInfo,
) -> Result<UpdateCheckResult, String> {
    let current = parse_semver(current_version)
        .ok_or_else(|| format!("Invalid current version string: '{current_version}'"))?;

    if release.version > current {
        Ok(UpdateCheckResult::UpdateAvailable(release))
    } else {
        Ok(UpdateCheckResult::UpToDate {
            current: current.to_string(),
            latest: release.version.to_string(),
        })
    }
}

/// Map an HTTP status code + body into an [`UpdateCheckResult`] (pure & testable offline).
fn process_http_response(
    current_version: &str,
    status_code: u32,
    body: &str,
) -> Result<UpdateCheckResult, String> {
    if status_code == 404 {
        return Ok(UpdateCheckResult::NoReleasesYet);
    }
    if status_code != 200 {
        return Err(format!("GitHub Releases API returned HTTP {status_code}"));
    }
    let release = parse_github_release_json(body)?;
    evaluate_release(current_version, release)
}

/// Manually check GitHub Releases for a newer official `rs-explorer` version over HTTPS.
///
/// Strictly opt-in: never called automatically on startup or in background timers.
/// Sends only `User-Agent: rs-explorer/<version>` and `Accept: application/vnd.github+json`
/// with zero telemetry or user identifiers.
pub fn check_latest_github_release(current_version: &str) -> Result<UpdateCheckResult, String> {
    // Validate `current_version` locally before touching the network.
    if parse_semver(current_version).is_none() {
        return Err(format!(
            "Invalid current version string: '{current_version}'"
        ));
    }

    let resp = winhttp::https_get_github_release(
        GITHUB_API_HOST,
        GITHUB_LATEST_RELEASE_PATH,
        current_version,
    )?;

    process_http_response(current_version, resp.status_code, &resp.body)
}

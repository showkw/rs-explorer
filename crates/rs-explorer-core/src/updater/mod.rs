//! Strictly opt-in, zero-telemetry GitHub Releases update checker.
//!
//! This module NEVER spawns background polling threads, NEVER telephones home on startup,
//! and sends zero user/host telemetry. Network requests occur ONLY when the caller explicitly
//! invokes [`check_latest_github_release`] after a manual user action, strictly querying the
//! official repository (`showkw/rs-explorer`) over TLS and verifying that release links stay
//! within `https://github.com/showkw/rs-explorer/`.

mod winhttp;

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

    Ok(ReleaseInfo {
        tag_name,
        version,
        html_url,
        published_at,
        summary,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_parses_prefixes_prereleases_and_build_metadata() {
        assert_eq!(
            parse_semver("v0.2.0"),
            Some(SemVer {
                major: 0,
                minor: 2,
                patch: 0,
                pre: None,
            })
        );
        assert_eq!(
            parse_semver("V1.4.9-rc.1+20260101"),
            Some(SemVer {
                major: 1,
                minor: 4,
                patch: 9,
                pre: Some("rc.1".to_string()),
            })
        );
        assert_eq!(parse_semver("0.1.0-beta.2"), parse_semver("v0.1.0-beta.2"));

        // Reject malformed SemVer strings.
        assert_eq!(parse_semver(""), None);
        assert_eq!(parse_semver("vv1.0.0"), None);
        assert_eq!(parse_semver("1.2"), None);
        assert_eq!(parse_semver("1.2.3.4"), None);
        assert_eq!(parse_semver("01.2.3"), None);
        assert_eq!(parse_semver("1.0.0-"), None);
        assert_eq!(parse_semver("1.0.0-rc.01"), None);
        assert_eq!(parse_semver("1.0.0-alpha..1"), None);
        assert_eq!(parse_semver("1.0.0+"), None);
    }

    #[test]
    fn semver_ordering_follows_semver_2_spec_for_prereleases() {
        let v_old = parse_semver("0.1.9").expect("valid");
        let v_alpha = parse_semver("0.2.0-alpha").expect("valid");
        let v_alpha1 = parse_semver("0.2.0-alpha.1").expect("valid");
        let v_num = parse_semver("0.2.0-1").expect("valid");
        let v_rc1 = parse_semver("0.2.0-rc.1").expect("valid");
        let v_rc2 = parse_semver("0.2.0-rc.2").expect("valid");
        let v_rc10 = parse_semver("0.2.0-rc.10").expect("valid");
        let v_stable = parse_semver("0.2.0").expect("valid");

        assert!(v_old < v_num);
        assert!(v_num < v_alpha);
        assert!(v_alpha < v_alpha1);
        assert!(v_alpha1 < v_rc1);
        assert!(v_rc1 < v_rc2);
        assert!(v_rc2 < v_rc10);
        assert!(v_rc10 < v_stable);

        assert!(is_newer_version("0.1.9", "0.2.0-rc.1"));
        assert!(is_newer_version("0.2.0-rc.1", "0.2.0"));
        assert!(is_newer_version("0.2.0-rc.2", "0.2.0-rc.10"));
        assert!(!is_newer_version("0.2.0", "0.2.0-rc.1"));
        assert!(!is_newer_version("0.2.0", "0.2.0"));
        assert!(!is_newer_version("0.2.0", "invalid"));
    }

    #[test]
    fn parses_valid_github_release_json_and_normalizes_summary() {
        let payload = r#"{
            "tag_name": "v0.2.0",
            "name": "rs-explorer 0.2.0",
            "html_url": "https://github.com/showkw/rs-explorer/releases/tag/v0.2.0",
            "published_at": "2026-05-01T12:00:00Z",
            "body": "Highlights:\r\n- Faster MFT search\r\n- High contrast theme",
            "draft": false
        }"#;

        let info = parse_github_release_json(payload).expect("valid release JSON");
        assert_eq!(info.tag_name, "v0.2.0");
        assert_eq!(info.version, parse_semver("0.2.0").expect("valid"));
        assert_eq!(
            info.html_url,
            "https://github.com/showkw/rs-explorer/releases/tag/v0.2.0"
        );
        assert_eq!(info.published_at.as_deref(), Some("2026-05-01T12:00:00Z"));
        assert_eq!(
            info.summary,
            "Highlights:\n- Faster MFT search\n- High contrast theme"
        );
    }

    #[test]
    fn rejects_untrusted_or_spoofed_release_urls_and_drafts() {
        let bad_urls = [
            "https://evil.example/showkw/rs-explorer/releases/tag/v0.2.0",
            "http://github.com/showkw/rs-explorer/releases/tag/v0.2.0",
            "https://github.com.evil.example/showkw/rs-explorer/releases/tag/v0.2.0",
            "https://github.com/showkw/rs-explorer-fork/releases/tag/v0.2.0",
            "https://github.com/showkw/rs-explorer/../../attacker/repo/releases/tag/v0.2.0",
            "https://github.com/showkw/rs-explorer/releases/tag/v0.2.0\\evil",
            "https://github.com/showkw/rs-explorer/@evil.example",
        ];

        for url in bad_urls {
            let payload = serde_json::json!({
                "tag_name": "v0.2.0",
                "html_url": url,
                "body": "spoof"
            })
            .to_string();
            let err = parse_github_release_json(&payload)
                .expect_err(&format!("URL must be rejected: {url}"));
            assert!(err.contains("Rejected"), "unexpected error: {err}");
        }

        let draft_payload = r#"{
            "tag_name": "v0.2.0",
            "html_url": "https://github.com/showkw/rs-explorer/releases/tag/v0.2.0",
            "draft": true
        }"#;
        assert!(parse_github_release_json(draft_payload).is_err());
    }

    #[test]
    fn evaluates_update_transitions_and_enforces_anti_rollback() {
        let release = parse_github_release_json(
            r#"{
                "tag_name": "v0.2.0",
                "html_url": "https://github.com/showkw/rs-explorer/releases/tag/v0.2.0",
                "body": "Release notes"
            }"#,
        )
        .expect("valid release");

        assert_eq!(
            evaluate_release("0.1.0", release.clone()).expect("eval"),
            UpdateCheckResult::UpdateAvailable(release.clone())
        );
        assert_eq!(
            evaluate_release("0.2.0-rc.1", release.clone()).expect("eval"),
            UpdateCheckResult::UpdateAvailable(release.clone())
        );
        assert_eq!(
            evaluate_release("0.2.0", release.clone()).expect("eval"),
            UpdateCheckResult::UpToDate {
                current: "0.2.0".to_string(),
                latest: "0.2.0".to_string(),
            }
        );
        // Anti-rollback: newer local build than latest tag reports UpToDate.
        assert_eq!(
            evaluate_release("0.3.0", release).expect("eval"),
            UpdateCheckResult::UpToDate {
                current: "0.3.0".to_string(),
                latest: "0.2.0".to_string(),
            }
        );
        // Invalid current version fails fast without network.
        assert!(check_latest_github_release("not-a-version").is_err());

        // HTTP 404 maps cleanly to `NoReleasesYet`; unexpected statuses fail explicitly.
        assert_eq!(
            process_http_response("0.1.0", 404, "").expect("404 handling"),
            UpdateCheckResult::NoReleasesYet
        );
        assert!(process_http_response("0.1.0", 503, "").is_err());
    }

    #[test]
    fn user_agent_strips_control_chars_and_crlf() {
        assert_eq!(winhttp::format_user_agent("0.1.0"), "rs-explorer/0.1.0");
        assert_eq!(
            winhttp::format_user_agent("0.1.0\r\nX-Injected: 1"),
            "rs-explorer/0.1.0X-Injected1"
        );
        assert_eq!(winhttp::format_user_agent("   "), "rs-explorer/unknown");
    }
}

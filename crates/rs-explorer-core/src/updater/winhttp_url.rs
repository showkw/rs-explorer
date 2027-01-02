//! Pure-Rust HTTPS URL validation, allowlist enforcement, and redirect resolution for WinHTTP
//! (zero `unsafe`).

/// Hard cap on GitHub Releases API JSON response size (256 KiB).
pub const MAX_RESPONSE_BYTES: usize = 256 * 1024;

/// Network timeout applied to API DNS/connect/send/receive (8 seconds).
pub const REQUEST_TIMEOUT_MS: i32 = 8_000;

/// Per-chunk receive timeout for streaming binary OTA downloads (20 seconds).
pub const DOWNLOAD_RECEIVE_TIMEOUT_MS: i32 = 20_000;

/// Maximum manual redirect hops permitted during an OTA asset download.
pub const MAX_REDIRECT_HOPS: usize = 5;

/// Strict lowercase HTTPS host allowlist permitted for OTA asset and checksum downloads.
pub const ALLOWED_DOWNLOAD_HOSTS: &[&str] = &[
    "github.com",
    "api.github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
    "github-releases.githubusercontent.com",
];

/// Validated HTTPS URL pointing strictly to an allowlisted host on default port 443.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ParsedHttpsUrl {
    pub host: String,
    pub path_and_query: String,
}

/// Raw HTTP status code and UTF-8 body returned by `https_get_github_release`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct HttpGetResponse {
    pub status_code: u32,
    pub body: String,
}

/// Streaming HTTPS download result with exact byte count and computed lowercase SHA-256 digest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DownloadOutcome {
    pub bytes_written: u64,
    pub sha256_hex: String,
}

/// Distinct failure classes for streaming HTTPS downloads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum WinHttpDownloadError {
    Cancelled,
    Network(String),
    Io(String),
}

/// Sanitize a version string into an RFC 7230-safe `User-Agent` value (`rs-explorer/<ver>`).
#[must_use]
pub(crate) fn format_user_agent(current_version: &str) -> String {
    let clean: String = current_version
        .trim()
        .bytes()
        .filter(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'+' | b'_'))
        .take(64)
        .map(char::from)
        .collect();
    if clean.is_empty() {
        "rs-explorer/unknown".to_string()
    } else {
        format!("rs-explorer/{clean}")
    }
}

/// Parse and strictly validate an HTTPS URL against [`ALLOWED_DOWNLOAD_HOSTS`].
///
/// Enforces `https://`, rejects userinfo (`@`), explicit ports (`:`), fragments (`#`),
/// whitespace/control characters, backslashes, and `..`/`%2e` path traversal segments.
pub(crate) fn parse_allowed_https_url(raw: &str) -> Result<ParsedHttpsUrl, String> {
    let trimmed = raw.trim();
    let rest = trimmed
        .strip_prefix("https://")
        .ok_or_else(|| format!("Rejected non-HTTPS download URL: {trimmed}"))?;

    if trimmed.bytes().any(|b| {
        b < 0x20
            || b == 0x7f
            || b.is_ascii_whitespace()
            || matches!(b, b'\\' | b'#' | b'<' | b'>' | b'"' | b'\'' | b'`')
    }) {
        return Err("Rejected download URL containing forbidden characters".to_string());
    }

    let slash = rest
        .find('/')
        .ok_or_else(|| "Rejected download URL missing path".to_string())?;
    let authority = &rest[..slash];
    let path_and_query = &rest[slash..];
    if authority.is_empty() || authority.contains(['@', ':', '[', ']']) {
        return Err(format!("Rejected invalid URL authority: {authority}"));
    }

    let host = authority.to_ascii_lowercase();
    if !ALLOWED_DOWNLOAD_HOSTS.contains(&host.as_str()) {
        return Err(format!("Rejected unapproved download host: {host}"));
    }

    let path_only = path_and_query
        .split_once('?')
        .map_or(path_and_query, |(p, _)| p);
    if !path_only.starts_with('/')
        || path_only
            .split('/')
            .any(|seg| seg == ".." || seg.to_ascii_lowercase().contains("%2e"))
    {
        return Err("Rejected download URL containing path traversal segment".to_string());
    }

    Ok(ParsedHttpsUrl {
        host,
        path_and_query: path_and_query.to_string(),
    })
}

/// Resolve an HTTP `Location` redirect header against `current` and enforce the host allowlist.
pub(crate) fn resolve_redirect_url(
    current: &ParsedHttpsUrl,
    location: &str,
) -> Result<ParsedHttpsUrl, String> {
    let loc = location.trim();
    if loc.is_empty() || loc.starts_with("//") {
        return Err(format!("Rejected unsafe redirect Location header: {loc}"));
    }
    if loc.starts_with('/') {
        let joined = format!("https://{}{loc}", current.host);
        return parse_allowed_https_url(&joined);
    }
    parse_allowed_https_url(loc)
}

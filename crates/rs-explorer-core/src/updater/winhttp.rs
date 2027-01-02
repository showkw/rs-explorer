//! Minimal, zero-dependency Windows `winhttp.dll` HTTPS client for release checks & OTA downloads.
//!
//! Enforces TLS 1.2+, explicit timeouts, strict host allowlists on manual redirect hops
//! (`WINHTTP_OPTION_REDIRECT_POLICY_NEVER`), bounded payload caps, streaming SHA-256 hashing,
//! cooperative cancellation, and deterministic RAII handle cleanup.

use std::sync::atomic::AtomicBool;

pub use super::winhttp_url::ALLOWED_DOWNLOAD_HOSTS;
#[cfg(not(windows))]
use super::winhttp_url::{DownloadOutcome, HttpGetResponse};
pub(crate) use super::winhttp_url::{WinHttpDownloadError, parse_allowed_https_url};
#[cfg(test)]
pub(crate) use super::winhttp_url::{format_user_agent, resolve_redirect_url};

#[cfg(windows)]
mod imp {
    use super::super::sha256::Sha256;
    use super::super::winhttp_ffi as ffi;
    use super::super::winhttp_ffi::WinHttpHandle;
    use super::super::winhttp_url::{
        DOWNLOAD_RECEIVE_TIMEOUT_MS, DownloadOutcome, HttpGetResponse, MAX_REDIRECT_HOPS,
        MAX_RESPONSE_BYTES, REQUEST_TIMEOUT_MS, WinHttpDownloadError, format_user_agent,
        parse_allowed_https_url, resolve_redirect_url,
    };
    use std::ffi::c_void;
    use std::io::Write;
    use std::sync::atomic::{AtomicBool, Ordering};
    use windows::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, GetLastError};
    use windows_core::{BOOL, PCWSTR, w};

    const MAX_HEADER_BYTES: u32 = 16 * 1024;

    fn to_wide_null(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn last_error_code() -> u32 {
        // SAFETY: `GetLastError` reads the calling thread's last Win32 error value.
        unsafe { GetLastError().0 }
    }

    fn set_u32_option(handle: &WinHttpHandle, option: u32, value: u32) -> BOOL {
        // SAFETY: `handle` is valid and `&value` points to 4 readable bytes matching `size_of::<u32>()`.
        unsafe {
            ffi::WinHttpSetOption(
                handle.raw().cast_const(),
                option,
                (&value as *const u32).cast::<c_void>(),
                std::mem::size_of::<u32>() as u32,
            )
        }
    }

    fn open_tls_session(
        current_version: &str,
        receive_timeout_ms: i32,
    ) -> Result<WinHttpHandle, String> {
        let user_agent = to_wide_null(&format_user_agent(current_version));
        // SAFETY: `user_agent` is NUL-terminated UTF-16; proxy pointers are null.
        let session_raw = unsafe {
            let h = ffi::WinHttpOpen(
                PCWSTR(user_agent.as_ptr()),
                ffi::WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                PCWSTR::null(),
                PCWSTR::null(),
                0,
            );
            if h.is_null() {
                ffi::WinHttpOpen(
                    PCWSTR(user_agent.as_ptr()),
                    ffi::WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
                    PCWSTR::null(),
                    PCWSTR::null(),
                    0,
                )
            } else {
                h
            }
        };
        let session = WinHttpHandle::new(session_raw)
            .ok_or_else(|| format!("WinHttpOpen failed (Win32 error {})", last_error_code()))?;

        // SAFETY: `session` is a valid WinHTTP handle; all timeouts are positive milliseconds.
        if !unsafe {
            ffi::WinHttpSetTimeouts(
                session.raw(),
                REQUEST_TIMEOUT_MS,
                REQUEST_TIMEOUT_MS,
                REQUEST_TIMEOUT_MS,
                receive_timeout_ms,
            )
        }
        .as_bool()
        {
            return Err(format!(
                "WinHttpSetTimeouts failed (Win32 error {})",
                last_error_code()
            ));
        }

        // Enforce TLS 1.2+ (preferring TLS 1.3 when supported by Windows Schannel).
        let tls12_13 =
            ffi::WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2 | ffi::WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_3;
        if !set_u32_option(&session, ffi::WINHTTP_OPTION_SECURE_PROTOCOLS, tls12_13).as_bool()
            && !set_u32_option(
                &session,
                ffi::WINHTTP_OPTION_SECURE_PROTOCOLS,
                ffi::WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2,
            )
            .as_bool()
        {
            return Err(format!(
                "Failed to enforce TLS 1.2+ on WinHTTP session (Win32 error {})",
                last_error_code()
            ));
        }
        Ok(session)
    }

    fn query_status_code(request: &WinHttpHandle) -> Result<u32, String> {
        let mut status_code: u32 = 0;
        let mut status_len = std::mem::size_of::<u32>() as u32;
        let mut header_index: u32 = 0;
        // SAFETY: `request` received a response; `status_code` is a 4-byte buffer for `QUERY_FLAG_NUMBER`.
        if !unsafe {
            ffi::WinHttpQueryHeaders(
                request.raw(),
                ffi::WINHTTP_QUERY_STATUS_CODE | ffi::WINHTTP_QUERY_FLAG_NUMBER,
                PCWSTR::null(),
                (&mut status_code as *mut u32).cast::<c_void>(),
                &mut status_len,
                &mut header_index,
            )
        }
        .as_bool()
        {
            return Err(format!(
                "WinHttpQueryHeaders(status) failed (Win32 error {})",
                last_error_code()
            ));
        }
        Ok(status_code)
    }

    fn query_wide_header(request: &WinHttpHandle, info_level: u32) -> Option<String> {
        let mut byte_len: u32 = 0;
        let mut idx: u32 = 0;
        // SAFETY: Sizing query with null buffer per WinHTTP contract.
        let _ = unsafe {
            ffi::WinHttpQueryHeaders(
                request.raw(),
                info_level,
                PCWSTR::null(),
                std::ptr::null_mut(),
                &mut byte_len,
                &mut idx,
            )
        };
        if last_error_code() != ERROR_INSUFFICIENT_BUFFER.0
            || byte_len == 0
            || byte_len > MAX_HEADER_BYTES
        {
            return None;
        }
        let mut buf = vec![0u16; (byte_len as usize).div_ceil(2)];
        let mut out_bytes = (buf.len() * 2) as u32;
        idx = 0;
        // SAFETY: `buf` is writable for `out_bytes` bytes.
        let ok = unsafe {
            ffi::WinHttpQueryHeaders(
                request.raw(),
                info_level,
                PCWSTR::null(),
                buf.as_mut_ptr().cast::<c_void>(),
                &mut out_bytes,
                &mut idx,
            )
        };
        if !ok.as_bool() {
            return None;
        }
        let units = ((out_bytes as usize) / 2).min(buf.len());
        let trimmed = buf[..units]
            .iter()
            .take_while(|&&u| u != 0)
            .copied()
            .collect::<Vec<u16>>();
        Some(String::from_utf16_lossy(&trimmed))
    }

    fn send_https_get(
        session: &WinHttpHandle,
        host: &str,
        path: &str,
        extra_headers: Option<&str>,
        redirect_policy: u32,
    ) -> Result<(WinHttpHandle, WinHttpHandle), String> {
        let host_w = to_wide_null(host);
        let path_w = to_wide_null(path);

        // SAFETY: `session` is valid and `host_w` is NUL-terminated UTF-16.
        let connect = WinHttpHandle::new(unsafe {
            ffi::WinHttpConnect(
                session.raw(),
                PCWSTR(host_w.as_ptr()),
                ffi::INTERNET_DEFAULT_HTTPS_PORT,
                0,
            )
        })
        .ok_or_else(|| format!("WinHttpConnect failed (Win32 error {})", last_error_code()))?;

        // SAFETY: `connect` is valid; verb and `path_w` are NUL-terminated UTF-16; strict TLS flag set.
        let request = WinHttpHandle::new(unsafe {
            ffi::WinHttpOpenRequest(
                connect.raw(),
                w!("GET"),
                PCWSTR(path_w.as_ptr()),
                PCWSTR::null(),
                PCWSTR::null(),
                std::ptr::null(),
                ffi::WINHTTP_FLAG_SECURE | ffi::WINHTTP_FLAG_REFRESH,
            )
        })
        .ok_or_else(|| {
            format!(
                "WinHttpOpenRequest failed (Win32 error {})",
                last_error_code()
            )
        })?;

        if !set_u32_option(
            &request,
            ffi::WINHTTP_OPTION_REDIRECT_POLICY,
            redirect_policy,
        )
        .as_bool()
        {
            return Err(format!(
                "WinHttpSetOption(REDIRECT_POLICY) failed (Win32 error {})",
                last_error_code()
            ));
        }

        let headers_w = extra_headers.map(to_wide_null);
        let (headers_ptr, headers_len) = match &headers_w {
            Some(buf) => (PCWSTR(buf.as_ptr()), buf.len().saturating_sub(1) as u32),
            None => (PCWSTR::null(), 0),
        };

        // SAFETY: `request` is valid; `headers_ptr` is null or NUL-terminated UTF-16 with `headers_len`.
        if !unsafe {
            ffi::WinHttpSendRequest(
                request.raw(),
                headers_ptr,
                headers_len,
                std::ptr::null(),
                0,
                0,
                0,
            )
        }
        .as_bool()
        {
            return Err(format!(
                "WinHttpSendRequest failed (Win32 error {})",
                last_error_code()
            ));
        }

        // SAFETY: `request` has been sent via `WinHttpSendRequest`; reserved parameter is null.
        if !unsafe { ffi::WinHttpReceiveResponse(request.raw(), std::ptr::null_mut()) }.as_bool() {
            return Err(format!(
                "WinHttpReceiveResponse failed (Win32 error {})",
                last_error_code()
            ));
        }

        Ok((connect, request))
    }

    /// Perform a single HTTPS GET request to the official GitHub Releases latest endpoint.
    pub(crate) fn https_get_github_release(
        host: &str,
        path: &str,
        current_version: &str,
    ) -> Result<HttpGetResponse, String> {
        let session = open_tls_session(current_version, REQUEST_TIMEOUT_MS)?;
        let (_connect, request) = send_https_get(
            &session,
            host,
            path,
            Some("Accept: application/vnd.github+json\r\nX-GitHub-Api-Version: 2022-11-28\r\n"),
            ffi::WINHTTP_OPTION_REDIRECT_POLICY_NEVER,
        )?;
        let status_code = query_status_code(&request)?;

        if status_code == 404 {
            return Ok(HttpGetResponse {
                status_code,
                body: String::new(),
            });
        }
        if status_code != 200 {
            return Err(format!("GitHub Releases API returned HTTP {status_code}"));
        }

        let mut raw_body = Vec::new();
        let mut chunk = [0u8; 8192];
        loop {
            let mut bytes_read: u32 = 0;
            // SAFETY: `request` has an active response body; `chunk` is writable for `chunk.len()` bytes.
            let ok = unsafe {
                ffi::WinHttpReadData(
                    request.raw(),
                    chunk.as_mut_ptr().cast::<c_void>(),
                    chunk.len() as u32,
                    &mut bytes_read,
                )
            };
            if !ok.as_bool() {
                return Err(format!(
                    "WinHttpReadData failed (Win32 error {})",
                    last_error_code()
                ));
            }
            if bytes_read == 0 {
                break;
            }
            let n = bytes_read as usize;
            if n > chunk.len() {
                return Err("WinHttpReadData reported invalid byte count".to_string());
            }
            if raw_body.len().saturating_add(n) > MAX_RESPONSE_BYTES {
                return Err(format!(
                    "GitHub Releases API response exceeded {MAX_RESPONSE_BYTES}-byte safety limit"
                ));
            }
            raw_body.extend_from_slice(&chunk[..n]);
        }

        let body = String::from_utf8(raw_body)
            .map_err(|err| format!("GitHub Releases API returned non-UTF-8 payload: {err}"))?;
        Ok(HttpGetResponse { status_code, body })
    }

    /// Stream an HTTPS asset to `writer` while enforcing [`super::ALLOWED_DOWNLOAD_HOSTS`] on
    /// every manual redirect hop, computing SHA-256 on the fly, and honoring cooperative cancel.
    pub(crate) fn https_download_stream<W, F>(
        initial_url: &str,
        current_version: &str,
        max_bytes: u64,
        writer: &mut W,
        cancelled: &AtomicBool,
        mut on_progress: F,
    ) -> Result<DownloadOutcome, WinHttpDownloadError>
    where
        W: Write,
        F: FnMut(u64, Option<u64>),
    {
        if cancelled.load(Ordering::Acquire) {
            return Err(WinHttpDownloadError::Cancelled);
        }
        let mut current =
            parse_allowed_https_url(initial_url).map_err(WinHttpDownloadError::Network)?;
        let session = open_tls_session(current_version, DOWNLOAD_RECEIVE_TIMEOUT_MS)
            .map_err(WinHttpDownloadError::Network)?;

        for hop in 0..=MAX_REDIRECT_HOPS {
            if cancelled.load(Ordering::Acquire) {
                return Err(WinHttpDownloadError::Cancelled);
            }
            let (_connect, request) = send_https_get(
                &session,
                &current.host,
                &current.path_and_query,
                None,
                ffi::WINHTTP_OPTION_REDIRECT_POLICY_NEVER,
            )
            .map_err(WinHttpDownloadError::Network)?;

            let status = query_status_code(&request).map_err(WinHttpDownloadError::Network)?;
            if matches!(status, 301 | 302 | 303 | 307 | 308) {
                if hop == MAX_REDIRECT_HOPS {
                    return Err(WinHttpDownloadError::Network(format!(
                        "Exceeded maximum redirect hops ({MAX_REDIRECT_HOPS})"
                    )));
                }
                let loc =
                    query_wide_header(&request, ffi::WINHTTP_QUERY_LOCATION).ok_or_else(|| {
                        WinHttpDownloadError::Network(format!(
                            "HTTP {status} redirect missing Location header"
                        ))
                    })?;
                current =
                    resolve_redirect_url(&current, &loc).map_err(WinHttpDownloadError::Network)?;
                continue;
            }
            if status != 200 {
                return Err(WinHttpDownloadError::Network(format!(
                    "Asset download returned unexpected HTTP {status}"
                )));
            }

            let content_length = query_wide_header(&request, ffi::WINHTTP_QUERY_CONTENT_LENGTH)
                .and_then(|s| s.trim().parse::<u64>().ok());
            if let Some(len) = content_length
                && len > max_bytes
            {
                return Err(WinHttpDownloadError::Network(format!(
                    "Remote file size ({len} bytes) exceeds {max_bytes}-byte safety limit"
                )));
            }

            let mut hasher = Sha256::new();
            let mut bytes_written: u64 = 0;
            let mut chunk = [0u8; 32 * 1024];
            on_progress(0, content_length);

            loop {
                if cancelled.load(Ordering::Acquire) {
                    return Err(WinHttpDownloadError::Cancelled);
                }
                let mut bytes_read: u32 = 0;
                // SAFETY: `request` has an active HTTP 200 body; `chunk` is writable for `chunk.len()`.
                let ok = unsafe {
                    ffi::WinHttpReadData(
                        request.raw(),
                        chunk.as_mut_ptr().cast::<c_void>(),
                        chunk.len() as u32,
                        &mut bytes_read,
                    )
                };
                if !ok.as_bool() {
                    return Err(WinHttpDownloadError::Network(format!(
                        "WinHttpReadData failed (Win32 error {})",
                        last_error_code()
                    )));
                }
                if bytes_read == 0 {
                    break;
                }
                let n = bytes_read as usize;
                if n > chunk.len() {
                    return Err(WinHttpDownloadError::Network(
                        "WinHttpReadData reported invalid byte count".to_string(),
                    ));
                }
                let next_total = bytes_written.saturating_add(n as u64);
                if next_total > max_bytes {
                    return Err(WinHttpDownloadError::Network(format!(
                        "Downloaded stream exceeded {max_bytes}-byte safety limit"
                    )));
                }
                writer
                    .write_all(&chunk[..n])
                    .map_err(|e| WinHttpDownloadError::Io(e.to_string()))?;
                hasher.update(&chunk[..n]);
                bytes_written = next_total;
                on_progress(bytes_written, content_length);
            }

            if let Some(expected_len) = content_length
                && bytes_written != expected_len
            {
                return Err(WinHttpDownloadError::Network(format!(
                    "Truncated download: received {bytes_written} of {expected_len} bytes"
                )));
            }
            return Ok(DownloadOutcome {
                bytes_written,
                sha256_hex: hasher.finalize_hex(),
            });
        }

        Err(WinHttpDownloadError::Network(
            "Redirect loop terminated unexpectedly".to_string(),
        ))
    }
}

#[cfg(not(windows))]
mod imp {
    use super::{DownloadOutcome, HttpGetResponse, WinHttpDownloadError};
    use std::io::Write;
    use std::sync::atomic::AtomicBool;

    pub(crate) fn https_get_github_release(
        _host: &str,
        _path: &str,
        _current_version: &str,
    ) -> Result<HttpGetResponse, String> {
        Err("WinHTTP update checking is only supported on Windows".to_string())
    }

    pub(crate) fn https_download_stream<W, F>(
        _initial_url: &str,
        _current_version: &str,
        _max_bytes: u64,
        _writer: &mut W,
        _cancelled: &AtomicBool,
        _on_progress: F,
    ) -> Result<DownloadOutcome, WinHttpDownloadError>
    where
        W: Write,
        F: FnMut(u64, Option<u64>),
    {
        Err(WinHttpDownloadError::Network(
            "WinHTTP OTA download is only supported on Windows".to_string(),
        ))
    }
}

pub(crate) use imp::{https_download_stream, https_get_github_release};

/// Download a bounded UTF-8 text asset (such as `SHA256SUMS.txt`) using strict redirect rules.
pub(crate) fn https_download_text(
    url: &str,
    current_version: &str,
    max_bytes: u64,
    cancelled: &AtomicBool,
) -> Result<String, WinHttpDownloadError> {
    let mut buf = Vec::new();
    let _ = https_download_stream(
        url,
        current_version,
        max_bytes,
        &mut buf,
        cancelled,
        |_, _| {},
    )?;
    String::from_utf8(buf)
        .map_err(|e| WinHttpDownloadError::Network(format!("Non-UTF-8 text asset: {e}")))
}

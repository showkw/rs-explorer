//! Minimal, zero-dependency Windows `winhttp.dll` HTTPS GET client for opt-in release checks.
//!
//! Enforces TLS (`WINHTTP_FLAG_SECURE`, TLS 1.2+), disallows HTTPS-to-HTTP redirect downgrades,
//! applies strict 8-second timeouts, caps response body size at 256 KiB, and releases all WinHTTP
//! handles deterministically via RAII guards.

/// Hard cap on response payload size (256 KiB) to bound memory allocation on untrusted input.
pub const MAX_RESPONSE_BYTES: usize = 256 * 1024;

/// Network timeout applied to DNS resolve, TCP connect, send, and receive (8 seconds).
pub const REQUEST_TIMEOUT_MS: i32 = 8_000;

/// Sanitize a version string into an RFC 7230-safe `User-Agent` value (`rs-explorer/<ver>`).
///
/// Strips control characters, whitespace, and non-token symbols so user-agent formatting can
/// never inject HTTP headers or leak host/OS telemetry.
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

/// Raw HTTP status code and UTF-8 body returned by [`https_get_github_release`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct HttpGetResponse {
    pub status_code: u32,
    pub body: String,
}

#[cfg(windows)]
mod imp {
    use super::{HttpGetResponse, MAX_RESPONSE_BYTES, REQUEST_TIMEOUT_MS, format_user_agent};
    use std::ffi::c_void;
    use windows::Win32::Foundation::GetLastError;
    use windows_core::{BOOL, PCWSTR, w};

    const WINHTTP_ACCESS_TYPE_DEFAULT_PROXY: u32 = 0;
    const WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY: u32 = 4;
    const INTERNET_DEFAULT_HTTPS_PORT: u16 = 443;
    const WINHTTP_FLAG_REFRESH: u32 = 0x0000_0100;
    const WINHTTP_FLAG_SECURE: u32 = 0x0080_0000;
    const WINHTTP_OPTION_SECURE_PROTOCOLS: u32 = 84;
    const WINHTTP_OPTION_REDIRECT_POLICY: u32 = 88;
    const WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP: u32 = 1;
    const WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2: u32 = 0x0000_0800;
    const WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_3: u32 = 0x0000_2000;
    const WINHTTP_QUERY_STATUS_CODE: u32 = 19;
    const WINHTTP_QUERY_FLAG_NUMBER: u32 = 0x2000_0000;

    mod ffi {
        use std::ffi::c_void;
        use windows_core::{BOOL, PCWSTR};

        windows_core::link!("winhttp.dll" "system" fn WinHttpOpen(
            pszagentw: PCWSTR,
            dwaccesstype: u32,
            pszproxyw: PCWSTR,
            pszproxybypassw: PCWSTR,
            dwflags: u32
        ) -> *mut c_void);

        windows_core::link!("winhttp.dll" "system" fn WinHttpSetTimeouts(
            hinternet: *mut c_void,
            nresolvetimeout: i32,
            nconnecttimeout: i32,
            nsendtimeout: i32,
            nreceivetimeout: i32
        ) -> BOOL);

        windows_core::link!("winhttp.dll" "system" fn WinHttpSetOption(
            hinternet: *const c_void,
            dwoption: u32,
            lpbuffer: *const c_void,
            dwbufferlength: u32
        ) -> BOOL);

        windows_core::link!("winhttp.dll" "system" fn WinHttpConnect(
            hsession: *mut c_void,
            pswzservername: PCWSTR,
            nserverport: u16,
            dwreserved: u32
        ) -> *mut c_void);

        windows_core::link!("winhttp.dll" "system" fn WinHttpOpenRequest(
            hconnect: *mut c_void,
            pwszverb: PCWSTR,
            pwszobjectname: PCWSTR,
            pwszversion: PCWSTR,
            pwszreferrer: PCWSTR,
            ppwszaccepttypes: *const PCWSTR,
            dwflags: u32
        ) -> *mut c_void);

        windows_core::link!("winhttp.dll" "system" fn WinHttpSendRequest(
            hrequest: *mut c_void,
            lpszheaders: PCWSTR,
            dwheaderslength: u32,
            lpoptional: *const c_void,
            dwoptionallength: u32,
            dwtotallength: u32,
            dwcontext: usize
        ) -> BOOL);

        windows_core::link!("winhttp.dll" "system" fn WinHttpReceiveResponse(
            hrequest: *mut c_void,
            lpreserved: *mut c_void
        ) -> BOOL);

        windows_core::link!("winhttp.dll" "system" fn WinHttpQueryHeaders(
            hrequest: *mut c_void,
            dwinfolevel: u32,
            pwszname: PCWSTR,
            lpbuffer: *mut c_void,
            lpdwbufferlength: *mut u32,
            lpdwindex: *mut u32
        ) -> BOOL);

        windows_core::link!("winhttp.dll" "system" fn WinHttpReadData(
            hrequest: *mut c_void,
            lpbuffer: *mut c_void,
            dwnumberofbytestoread: u32,
            lpdwnumberofbytesread: *mut u32
        ) -> BOOL);

        windows_core::link!("winhttp.dll" "system" fn WinHttpCloseHandle(
            hinternet: *mut c_void
        ) -> BOOL);
    }

    /// RAII wrapper guaranteeing `WinHttpCloseHandle` runs on all exits in LIFO order.
    struct WinHttpHandle(*mut c_void);

    impl WinHttpHandle {
        fn new(raw: *mut c_void) -> Option<Self> {
            (!raw.is_null()).then_some(Self(raw))
        }

        fn raw(&self) -> *mut c_void {
            self.0
        }
    }

    impl Drop for WinHttpHandle {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: `self.0` is an exclusively owned live WinHTTP handle.
                let _ = unsafe { ffi::WinHttpCloseHandle(self.0) };
            }
        }
    }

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

    /// Perform a single HTTPS GET request to `https://api.github.com/repos/showkw/rs-explorer/releases/latest`.
    pub(crate) fn https_get_github_release(
        host: &str,
        path: &str,
        current_version: &str,
    ) -> Result<HttpGetResponse, String> {
        let user_agent = to_wide_null(&format_user_agent(current_version));
        let host_w = to_wide_null(host);
        let path_w = to_wide_null(path);

        // SAFETY: `user_agent` is a valid NUL-terminated UTF-16 string; proxy pointers are null.
        let session_raw = unsafe {
            let h = ffi::WinHttpOpen(
                PCWSTR(user_agent.as_ptr()),
                WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                PCWSTR::null(),
                PCWSTR::null(),
                0,
            );
            if h.is_null() {
                ffi::WinHttpOpen(
                    PCWSTR(user_agent.as_ptr()),
                    WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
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

        // SAFETY: `session` is a valid WinHTTP session handle; timeouts are positive milliseconds.
        if !unsafe {
            ffi::WinHttpSetTimeouts(
                session.raw(),
                REQUEST_TIMEOUT_MS,
                REQUEST_TIMEOUT_MS,
                REQUEST_TIMEOUT_MS,
                REQUEST_TIMEOUT_MS,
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
        let tls12_13 = WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2 | WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_3;
        if !set_u32_option(&session, WINHTTP_OPTION_SECURE_PROTOCOLS, tls12_13).as_bool() {
            let _ = set_u32_option(
                &session,
                WINHTTP_OPTION_SECURE_PROTOCOLS,
                WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2,
            );
        }

        // SAFETY: `session` is valid and `host_w` is NUL-terminated UTF-16.
        let connect = WinHttpHandle::new(unsafe {
            ffi::WinHttpConnect(
                session.raw(),
                PCWSTR(host_w.as_ptr()),
                INTERNET_DEFAULT_HTTPS_PORT,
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
                WINHTTP_FLAG_SECURE | WINHTTP_FLAG_REFRESH,
            )
        })
        .ok_or_else(|| {
            format!(
                "WinHttpOpenRequest failed (Win32 error {})",
                last_error_code()
            )
        })?;

        // Prevent silent HTTPS -> HTTP downgrade redirects.
        let _ = set_u32_option(
            &request,
            WINHTTP_OPTION_REDIRECT_POLICY,
            WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP,
        );

        let headers = to_wide_null(
            "Accept: application/vnd.github+json\r\nX-GitHub-Api-Version: 2022-11-28\r\n",
        );
        let headers_len = headers.len().saturating_sub(1) as u32;

        // SAFETY: `request` is valid and `headers` is NUL-terminated UTF-16 with exact length `headers_len`.
        if !unsafe {
            ffi::WinHttpSendRequest(
                request.raw(),
                PCWSTR(headers.as_ptr()),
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

        let mut status_code: u32 = 0;
        let mut status_len = std::mem::size_of::<u32>() as u32;
        let mut header_index: u32 = 0;
        // SAFETY: `request` received a response; `status_code` is a 4-byte buffer matching `QUERY_FLAG_NUMBER`.
        if !unsafe {
            ffi::WinHttpQueryHeaders(
                request.raw(),
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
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

        // Short-circuit 404 (no published releases yet) without allocating body storage.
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
            // SAFETY: `request` is open with an active response body; `chunk` is writable for `chunk.len()` bytes.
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
}

#[cfg(not(windows))]
mod imp {
    use super::HttpGetResponse;

    pub(crate) fn https_get_github_release(
        _host: &str,
        _path: &str,
        _current_version: &str,
    ) -> Result<HttpGetResponse, String> {
        Err("WinHTTP update checking is only supported on Windows".to_string())
    }
}

pub(crate) use imp::https_get_github_release;

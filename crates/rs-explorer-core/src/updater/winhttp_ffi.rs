//! Raw `winhttp.dll` FFI bindings and RAII handle guard (Windows only).

use std::ffi::c_void;
use windows_core::{BOOL, PCWSTR};

pub(crate) const WINHTTP_ACCESS_TYPE_DEFAULT_PROXY: u32 = 0;
pub(crate) const WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY: u32 = 4;
pub(crate) const INTERNET_DEFAULT_HTTPS_PORT: u16 = 443;
pub(crate) const WINHTTP_FLAG_REFRESH: u32 = 0x0000_0100;
pub(crate) const WINHTTP_FLAG_SECURE: u32 = 0x0080_0000;
pub(crate) const WINHTTP_OPTION_SECURE_PROTOCOLS: u32 = 84;
pub(crate) const WINHTTP_OPTION_REDIRECT_POLICY: u32 = 88;
pub(crate) const WINHTTP_OPTION_REDIRECT_POLICY_NEVER: u32 = 0;
pub(crate) const WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2: u32 = 0x0000_0800;
pub(crate) const WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_3: u32 = 0x0000_2000;
pub(crate) const WINHTTP_QUERY_CONTENT_LENGTH: u32 = 5;
pub(crate) const WINHTTP_QUERY_STATUS_CODE: u32 = 19;
pub(crate) const WINHTTP_QUERY_LOCATION: u32 = 33;
pub(crate) const WINHTTP_QUERY_FLAG_NUMBER: u32 = 0x2000_0000;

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

/// RAII wrapper guaranteeing `WinHttpCloseHandle` runs on all exits in LIFO order.
pub(crate) struct WinHttpHandle(*mut c_void);

impl WinHttpHandle {
    pub(crate) fn new(raw: *mut c_void) -> Option<Self> {
        (!raw.is_null()).then_some(Self(raw))
    }

    pub(crate) fn raw(&self) -> *mut c_void {
        self.0
    }
}

impl Drop for WinHttpHandle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: `self.0` is an exclusively owned live WinHTTP handle.
            let _ = unsafe { WinHttpCloseHandle(self.0) };
        }
    }
}

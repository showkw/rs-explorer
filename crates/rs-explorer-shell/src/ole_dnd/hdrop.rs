//! Win32 `CF_HDROP` `HGLOBAL` marshalling and `STGMEDIUM` RAII extraction helpers.
//!
//! Uses exact Win32 C ABI definitions for `STGMEDIUM` and `ole32!ReleaseStgMedium` so the crate
//! remains compatible with the workspace's locked `windows` 0.62 feature set without modifying
//! `Cargo.toml`.

#[cfg(windows)]
use std::ffi::c_void;
use std::path::PathBuf;

use crate::ShellError;

/// Maximum number of file entries extracted from a single `CF_HDROP` payload to guard against
/// pathological drag sources.
#[cfg(windows)]
const MAX_HDROP_FILES: usize = 65_536;

/// Exact Win32 `STGMEDIUM` C ABI layout (`objidl.h`), pointer-aligned across x64 and ARM64.
#[cfg(windows)]
#[repr(C)]
pub(crate) struct RawStgMedium {
    pub(crate) tymed: u32,
    pub(crate) data: *mut c_void,
    pub(crate) p_unk_for_release: *mut c_void,
}

#[cfg(windows)]
impl Default for RawStgMedium {
    fn default() -> Self {
        Self {
            tymed: 0,
            data: std::ptr::null_mut(),
            p_unk_for_release: std::ptr::null_mut(),
        }
    }
}

#[cfg(windows)]
#[link(name = "ole32")]
unsafe extern "system" {
    fn ReleaseStgMedium(pmedium: *mut RawStgMedium);
}

/// RAII wrapper guaranteeing `ole32!ReleaseStgMedium` runs on every exit path.
#[cfg(windows)]
pub(crate) struct StgMediumGuard(pub(crate) RawStgMedium);

#[cfg(windows)]
impl Drop for StgMediumGuard {
    fn drop(&mut self) {
        if self.0.tymed != 0 || !self.0.data.is_null() || !self.0.p_unk_for_release.is_null() {
            // SAFETY: `self.0` was populated by a successful `IDataObject::GetData` call.
            unsafe { ReleaseStgMedium(&mut self.0) };
        }
    }
}

/// Serialize file paths into a newly allocated Win32 `CF_HDROP` movable `HGLOBAL` containing a
/// `DROPFILES` header followed by a double-NUL-terminated UTF-16LE path list.
#[cfg(windows)]
pub fn build_hdrop_hglobal(
    paths: &[PathBuf],
) -> Result<windows::Win32::Foundation::HGLOBAL, ShellError> {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Foundation::{GlobalFree, HGLOBAL, POINT};
    use windows::Win32::System::Memory::{
        GMEM_MOVEABLE, GMEM_ZEROINIT, GlobalAlloc, GlobalLock, GlobalUnlock,
    };
    use windows::Win32::UI::Shell::DROPFILES;
    use windows::core::BOOL;

    let mut list_w: Vec<u16> = Vec::new();
    for path in paths {
        let mut units: Vec<u16> = path.as_os_str().encode_wide().collect();
        // Strip any interior NULs defensively so one malformed path cannot truncate subsequent ones.
        units.retain(|&u| u != 0);
        if units.is_empty() {
            continue;
        }
        list_w.extend_from_slice(&units);
        list_w.push(0);
    }
    if list_w.is_empty() {
        list_w.push(0);
    }
    list_w.push(0);

    let header_len = std::mem::size_of::<DROPFILES>();
    let payload_bytes = list_w
        .len()
        .checked_mul(std::mem::size_of::<u16>())
        .and_then(|n| n.checked_add(header_len))
        .ok_or_else(|| ShellError::Validation("拖拽路径列表超出内存上限".to_string()))?;

    // SAFETY: Allocates zero-initialized movable global memory for `CF_HDROP` handoff.
    let hglobal: HGLOBAL = unsafe { GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, payload_bytes) }
        .map_err(|e| ShellError::Windows(format!("分配 CF_HDROP 内存失败: {e}")))?;

    // SAFETY: `hglobal` is valid freshly allocated movable memory.
    let raw_ptr = unsafe { GlobalLock(hglobal) };
    if raw_ptr.is_null() {
        // SAFETY: Free allocation on lock failure to prevent memory leak.
        let _ = unsafe { GlobalFree(Some(hglobal)) };
        return Err(ShellError::Windows("锁定 CF_HDROP 内存失败".to_string()));
    }

    let header = DROPFILES {
        pFiles: header_len as u32,
        pt: POINT { x: 0, y: 0 },
        fNC: BOOL(0),
        fWide: BOOL(1),
    };
    // SAFETY: `raw_ptr` points to `payload_bytes >= header_len + list_w.len() * 2` writable bytes.
    unsafe {
        std::ptr::write(raw_ptr.cast::<DROPFILES>(), header);
        let dst = raw_ptr.cast::<u8>().add(header_len).cast::<u16>();
        std::ptr::copy_nonoverlapping(list_w.as_ptr(), dst, list_w.len());
        let _ = GlobalUnlock(hglobal);
    }

    Ok(hglobal)
}

/// Safely decode file paths from a Win32 `CF_HDROP` `HGLOBAL` via `GlobalLock` validation and
/// `DragQueryFileW` without touching the filesystem.
#[cfg(windows)]
pub fn extract_hdrop_files_from_hglobal(
    hglobal: windows::Win32::Foundation::HGLOBAL,
) -> Vec<PathBuf> {
    use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
    use windows::Win32::UI::Shell::{DROPFILES, DragQueryFileW, HDROP};

    if hglobal.is_invalid() {
        return Vec::new();
    }

    // SAFETY: Query total byte size of the `HGLOBAL` block before locking.
    let block_bytes = unsafe { GlobalSize(hglobal) };
    if block_bytes < std::mem::size_of::<DROPFILES>() {
        return Vec::new();
    }

    // SAFETY: Lock `hglobal` to validate the `DROPFILES` header offset before invoking Shell API.
    let locked = unsafe { GlobalLock(hglobal) };
    if locked.is_null() {
        return Vec::new();
    }
    // SAFETY: `block_bytes >= size_of::<DROPFILES>()` was verified above.
    let p_files = unsafe { std::ptr::read_unaligned(locked.cast::<DROPFILES>()).pFiles } as usize;
    // SAFETY: Matches the successful `GlobalLock` immediately above.
    let _ = unsafe { GlobalUnlock(hglobal) };

    if p_files < std::mem::size_of::<DROPFILES>() || p_files >= block_bytes {
        return Vec::new();
    }

    let hdrop = HDROP(hglobal.0);
    // SAFETY: `hdrop` wraps a validated `DROPFILES` `HGLOBAL`; `0xFFFF_FFFF` queries item count.
    let count = unsafe { DragQueryFileW(hdrop, 0xFFFF_FFFF, None) } as usize;
    let bounded_count = count.min(MAX_HDROP_FILES);
    let mut out = Vec::with_capacity(bounded_count.min(256));

    for idx in 0..bounded_count {
        // SAFETY: Query required UTF-16 code-unit length for dropped entry `idx`.
        let len = unsafe { DragQueryFileW(hdrop, idx as u32, None) };
        if len == 0 || len > 32_768 {
            continue;
        }
        let mut buf = vec![0u16; (len + 1) as usize];
        // SAFETY: `buf` has space for `len + 1` UTF-16 code units including NUL terminator.
        let copied = unsafe { DragQueryFileW(hdrop, idx as u32, Some(&mut buf)) };
        if copied > 0 {
            out.push(PathBuf::from(String::from_utf16_lossy(
                &buf[..copied as usize],
            )));
        }
    }

    out
}

/// Extract `CF_HDROP` file paths from a COM [`IDataObject`] using `GetData` + `GlobalLock` +
/// `DragQueryFileW` + `ReleaseStgMedium` with zero disk I/O.
#[cfg(windows)]
pub(crate) fn extract_hdrop_files_from_data_object(
    data_obj: &windows::Win32::System::Com::IDataObject,
) -> Vec<PathBuf> {
    use windows::Win32::Foundation::HGLOBAL;
    use windows::Win32::System::Com::{DVASPECT_CONTENT, FORMATETC, TYMED_HGLOBAL};
    use windows::Win32::System::Ole::CF_HDROP;
    use windows::core::{HRESULT, Interface};

    let format = FORMATETC {
        cfFormat: CF_HDROP.0,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
    };

    type GetDataFn = unsafe extern "system" fn(
        this: *mut c_void,
        pformatetcin: *const FORMATETC,
        pmedium: *mut RawStgMedium,
    ) -> HRESULT;

    let vtbl_slots = Interface::vtable(data_obj) as *const _ as *const usize;
    // SAFETY: COM `IDataObject` vtable slot 3 is `GetData` per fixed COM binary specification
    // (0=QueryInterface, 1=AddRef, 2=Release, 3=GetData).
    let get_data: GetDataFn =
        unsafe { std::mem::transmute::<usize, GetDataFn>(*vtbl_slots.add(3)) };

    let mut raw_medium = RawStgMedium::default();
    // SAFETY: `data_obj` is a valid COM `IDataObject`, `format` and `raw_medium` are stack-allocated.
    let hr = unsafe { get_data(Interface::as_raw(data_obj), &format, &mut raw_medium) };
    if hr.is_err() {
        return Vec::new();
    }

    let guard = StgMediumGuard(raw_medium);
    if (guard.0.tymed & (TYMED_HGLOBAL.0 as u32)) == 0 || guard.0.data.is_null() {
        return Vec::new();
    }

    extract_hdrop_files_from_hglobal(HGLOBAL(guard.0.data))
}

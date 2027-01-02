//! Win32 `CF_HDROP` `HGLOBAL` marshalling and `STGMEDIUM` RAII extraction helpers.
//!
//! Uses exact Win32 C ABI definitions for `STGMEDIUM` and `ole32!ReleaseStgMedium` so the crate
//! remains compatible with the workspace's locked `windows` 0.62 feature set without modifying
//! `Cargo.toml`.

#[cfg(windows)]
use std::ffi::c_void;
use std::path::PathBuf;

use crate::ShellError;

/// Maximum number of file entries accepted from a single `CF_HDROP` payload.
/// Payloads exceeding this bound are rejected explicitly rather than silently truncated.
#[cfg(windows)]
pub const MAX_HDROP_FILES: usize = 65_536;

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
    fn CoMarshalInterThreadInterfaceInStream(
        riid: *const windows::core::GUID,
        punk: *mut c_void,
        ppstm: *mut *mut c_void,
    ) -> windows::core::HRESULT;
    fn CoGetInterfaceAndReleaseStream(
        pstm: *mut c_void,
        riid: *const windows::core::GUID,
        ppv: *mut *mut c_void,
    ) -> windows::core::HRESULT;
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

/// Safely decode file paths from a Win32 `CF_HDROP` `HGLOBAL` via `GlobalSize`/`GlobalLock`
/// validation and `DragQueryFileW`, explicitly rejecting lists above [`MAX_HDROP_FILES`] instead
/// of silently truncating dropped files.
#[cfg(windows)]
pub fn extract_hdrop_files_checked(
    hglobal: windows::Win32::Foundation::HGLOBAL,
) -> Result<Vec<PathBuf>, ShellError> {
    use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
    use windows::Win32::UI::Shell::{DROPFILES, DragQueryFileW, HDROP};

    if hglobal.is_invalid() {
        return Ok(Vec::new());
    }

    // SAFETY: Query total byte size of the `HGLOBAL` block before locking.
    let block_bytes = unsafe { GlobalSize(hglobal) };
    if block_bytes < std::mem::size_of::<DROPFILES>() {
        return Ok(Vec::new());
    }

    // SAFETY: Lock `hglobal` to validate the `DROPFILES` header offset before invoking Shell API.
    let locked = unsafe { GlobalLock(hglobal) };
    if locked.is_null() {
        return Ok(Vec::new());
    }
    // SAFETY: `block_bytes >= size_of::<DROPFILES>()` was verified above.
    let p_files = unsafe { std::ptr::read_unaligned(locked.cast::<DROPFILES>()).pFiles } as usize;
    // SAFETY: Matches the successful `GlobalLock` immediately above.
    let _ = unsafe { GlobalUnlock(hglobal) };

    if p_files < std::mem::size_of::<DROPFILES>() || p_files >= block_bytes {
        return Ok(Vec::new());
    }

    let hdrop = HDROP(hglobal.0);
    // SAFETY: `hdrop` wraps a validated `DROPFILES` `HGLOBAL`; `0xFFFF_FFFF` queries item count.
    let count = unsafe { DragQueryFileW(hdrop, 0xFFFF_FFFF, None) } as usize;
    if count > MAX_HDROP_FILES {
        return Err(ShellError::Validation(format!(
            "拖放文件数量 ({count}) 超出安全上限 ({MAX_HDROP_FILES})，已取消本次操作"
        )));
    }
    let mut out = Vec::with_capacity(count.min(256));

    for idx in 0..count {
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

    Ok(out)
}

/// Convenience helper decoding `CF_HDROP` paths from an `HGLOBAL` (returns empty on error).
#[cfg(windows)]
#[must_use]
pub fn extract_hdrop_files_from_hglobal(
    hglobal: windows::Win32::Foundation::HGLOBAL,
) -> Vec<PathBuf> {
    extract_hdrop_files_checked(hglobal).unwrap_or_default()
}

/// Non-rendering format check (`IDataObject::QueryGetData`) verifying whether the drag source
/// offers `CF_HDROP` (`TYMED_HGLOBAL`) without triggering delayed rendering during `DragEnter`.
#[cfg(windows)]
pub(crate) fn data_object_has_hdrop(data_obj: &windows::Win32::System::Com::IDataObject) -> bool {
    use windows::Win32::Foundation::S_OK;
    use windows::Win32::System::Com::{DVASPECT_CONTENT, FORMATETC, TYMED_HGLOBAL};
    use windows::Win32::System::Ole::CF_HDROP;

    let format = FORMATETC {
        cfFormat: CF_HDROP.0,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
    };
    // SAFETY: `data_obj` is a valid COM `IDataObject` and `format` is stack-allocated.
    unsafe { data_obj.QueryGetData(&format) == S_OK }
}

/// Extract `CF_HDROP` file paths from a COM [`IDataObject`] using `GetData` + `GlobalLock` +
/// `DragQueryFileW` + `ReleaseStgMedium`, propagating oversized-list validation errors cleanly.
#[cfg(windows)]
pub(crate) fn extract_hdrop_files_from_data_object(
    data_obj: &windows::Win32::System::Com::IDataObject,
) -> Result<Vec<PathBuf>, ShellError> {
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
    // (0=QueryInterface, 1=AddRef, 2=Release, 3=GetData); slot has pointer size & alignment.
    let get_data: GetDataFn = unsafe { *vtbl_slots.add(3).cast::<GetDataFn>() };

    let mut raw_medium = RawStgMedium::default();
    // SAFETY: `data_obj` is a valid COM `IDataObject`, `format` and `raw_medium` are stack-allocated.
    let hr = unsafe { get_data(Interface::as_raw(data_obj), &format, &mut raw_medium) };
    if hr.is_err() {
        return Ok(Vec::new());
    }

    let guard = StgMediumGuard(raw_medium);
    if (guard.0.tymed & (TYMED_HGLOBAL.0 as u32)) == 0 || guard.0.data.is_null() {
        return Ok(Vec::new());
    }

    extract_hdrop_files_checked(HGLOBAL(guard.0.data))
}

/// Complete a pending asynchronous OLE `IDataObjectAsyncCapability` drop once the consumer
/// finishes (or cancels/fails) copying or moving the dropped files.
pub fn complete_async_ole_drop(op_id: u64, succeeded: bool) {
    #[cfg(windows)]
    {
        if let Some(tx) = async_drop_registry()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&op_id)
        {
            let _ = tx.send(succeeded);
        }
    }
    #[cfg(not(windows))]
    {
        let _ = (op_id, succeeded);
    }
}

#[cfg(windows)]
fn async_drop_registry()
-> &'static std::sync::Mutex<std::collections::HashMap<u64, crossbeam_channel::Sender<bool>>> {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};
    static REG: OnceLock<Mutex<HashMap<u64, crossbeam_channel::Sender<bool>>>> = OnceLock::new();
    REG.get_or_init(|| Mutex::new(HashMap::new()))
}

#[cfg(windows)]
struct EndOperationGuard {
    cap: Option<windows::Win32::UI::Shell::IDataObjectAsyncCapability>,
    hr: windows::core::HRESULT,
}

#[cfg(windows)]
impl Drop for EndOperationGuard {
    fn drop(&mut self) {
        if let Some(cap) = self.cap.take() {
            use windows::Win32::System::Ole::DROPEFFECT_NONE;
            // SAFETY: Balances `StartOperation` exactly once on the worker COM STA thread.
            let _ = unsafe { cap.EndOperation(self.hr, None, DROPEFFECT_NONE.0) };
        }
    }
}

/// If the drag source implements Microsoft's `IDataObjectAsyncCapability` (`GetAsyncMode == TRUE`),
/// call `StartOperation`, marshal `IDataObject` across threads via
/// `CoMarshalInterThreadInterfaceInStream`, extract `CF_HDROP` off the window STA thread, and
/// hold `EndOperation` until the actual file transfer finishes or fails.
#[cfg(windows)]
pub(crate) fn try_start_async_hdrop_drop(
    data_obj: &windows::Win32::System::Com::IDataObject,
    target_dir: PathBuf,
    effect: super::OleDropEffect,
    x: i32,
    y: i32,
    tx: crossbeam_channel::Sender<super::OleDropEvent>,
) -> bool {
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::Duration;
    use windows::Win32::Foundation::{E_FAIL, S_OK};
    use windows::Win32::System::Com::{IDataObject, IStream};
    use windows::Win32::System::Ole::DROPEFFECT_NONE;
    use windows::Win32::UI::Shell::IDataObjectAsyncCapability;
    use windows::core::Interface;

    static NEXT_OP_ID: AtomicU64 = AtomicU64::new(1);

    let Ok(async_cap) = data_obj.cast::<IDataObjectAsyncCapability>() else {
        return false;
    };
    // SAFETY: Valid COM `IDataObjectAsyncCapability` pointer queried on the window STA thread.
    let is_async = unsafe { async_cap.GetAsyncMode() }.is_ok_and(|b| b.as_bool());
    if !is_async {
        return false;
    }
    // SAFETY: Notifies drag source that extraction & transfer will complete asynchronously.
    if unsafe { async_cap.StartOperation(None) }.is_err() {
        return false;
    }

    let mut raw_stream: *mut c_void = std::ptr::null_mut();
    // SAFETY: Marshals `IDataObject` into a COM stream for safe cross-STA extraction.
    let hr = unsafe {
        CoMarshalInterThreadInterfaceInStream(
            &IDataObject::IID,
            Interface::as_raw(data_obj),
            &mut raw_stream,
        )
    };
    if hr.is_err() || raw_stream.is_null() {
        // SAFETY: Rolls back started async operation on marshal failure.
        let _ = unsafe { async_cap.EndOperation(hr, None, DROPEFFECT_NONE.0) };
        return false;
    }

    let stream_addr = raw_stream as usize;
    let spawn = std::thread::Builder::new()
        .name("rs-explorer-ole-async-drop".to_string())
        .spawn(move || {
            let _com = crate::worker_guard::ComStaGuard::init();
            let mut raw_obj: *mut c_void = std::ptr::null_mut();
            // SAFETY: Unmarshals and releases `stream_addr` once on this COM STA thread.
            let unmarshal_hr = unsafe {
                CoGetInterfaceAndReleaseStream(
                    stream_addr as *mut c_void,
                    &IDataObject::IID,
                    &mut raw_obj,
                )
            };
            if unmarshal_hr.is_err() || raw_obj.is_null() {
                let _ = tx.try_send(super::OleDropEvent::DragLeave);
                return;
            }
            // SAFETY: `raw_obj` is an owned COM `IDataObject` pointer returned by unmarshalling.
            let obj = unsafe { IDataObject::from_raw(raw_obj) };
            let mut end_guard = EndOperationGuard {
                cap: obj.cast::<IDataObjectAsyncCapability>().ok(),
                hr: E_FAIL,
            };
            match extract_hdrop_files_from_data_object(&obj) {
                Ok(files) if !files.is_empty() => {
                    if !super::is_valid_drop_destination_strict(&files, &target_dir, effect) {
                        let _ = tx.try_send(super::OleDropEvent::DragLeave);
                        return;
                    }
                    let op_id = NEXT_OP_ID.fetch_add(1, Ordering::Relaxed);
                    let (done_tx, done_rx) = crossbeam_channel::bounded::<bool>(1);
                    async_drop_registry()
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .insert(op_id, done_tx);
                    if tx
                        .try_send(super::OleDropEvent::Drop {
                            files,
                            target_dir,
                            effect,
                            x,
                            y,
                            async_op_id: Some(op_id),
                        })
                        .is_ok()
                    {
                        let ok = done_rx
                            .recv_timeout(Duration::from_secs(3600))
                            .unwrap_or(false);
                        let _ = async_drop_registry()
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .remove(&op_id);
                        end_guard.hr = if ok { S_OK } else { E_FAIL };
                    } else {
                        let _ = async_drop_registry()
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .remove(&op_id);
                    }
                }
                Ok(_) => {
                    let _ = tx.try_send(super::OleDropEvent::DragLeave);
                }
                Err(err) => {
                    let _ = tx.try_send(super::OleDropEvent::DropError(err.to_string()));
                }
            }
        });
    if spawn.is_err() {
        // SAFETY: Thread spawn failed; release the marshalled stream and roll back `StartOperation`.
        let _ = unsafe { IStream::from_raw(raw_stream) };
        // SAFETY: Balances `StartOperation` on spawn failure before falling back.
        let _ = unsafe { async_cap.EndOperation(E_FAIL, None, DROPEFFECT_NONE.0) };
        return false;
    }
    true
}

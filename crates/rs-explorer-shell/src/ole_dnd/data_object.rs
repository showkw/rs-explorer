//! Real COM `IDataObject` + `IEnumFORMATETC` implementation serving `CF_HDROP` (`TYMED_HGLOBAL`)
//! for outgoing Windows OLE file drags (`DoDragDrop`).

#[cfg(windows)]
use std::ffi::c_void;
#[cfg(windows)]
use std::path::PathBuf;
#[cfg(windows)]
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering, fence};

#[cfg(windows)]
use super::hdrop::{RawStgMedium, build_hdrop_hglobal};

/// Create a real COM [`IDataObject`] serving `paths` as `CF_HDROP` (`TYMED_HGLOBAL`) and
/// implementing `IEnumFORMATETC` for outgoing Windows OLE drag-and-drop (`DoDragDrop`).
#[cfg(windows)]
pub(crate) fn create_file_drop_data_object(
    paths: Vec<PathBuf>,
) -> windows::Win32::System::Com::IDataObject {
    use windows::Win32::System::Com::IDataObject;
    use windows::core::Interface;

    let raw = Box::into_raw(Box::new(FileDropDataObjectRaw {
        vtable: &FILE_DROP_DATA_OBJECT_VTBL,
        ref_count: AtomicU32::new(1),
        paths,
    }));

    // SAFETY: `FileDropDataObjectRaw` begins with `*const RawIDataObjectVtbl` matching the exact
    // COM `IDataObject` ABI with initial reference count 1 owned by the returned `IDataObject`.
    unsafe { IDataObject::from_raw(raw.cast::<c_void>()) }
}

#[cfg(windows)]
#[repr(C)]
struct RawIDataObjectVtbl {
    query_interface: unsafe extern "system" fn(
        *mut c_void,
        *const windows::core::GUID,
        *mut *mut c_void,
    ) -> windows::core::HRESULT,
    add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
    get_data: unsafe extern "system" fn(
        *mut c_void,
        *const windows::Win32::System::Com::FORMATETC,
        *mut RawStgMedium,
    ) -> windows::core::HRESULT,
    get_data_here: unsafe extern "system" fn(
        *mut c_void,
        *const windows::Win32::System::Com::FORMATETC,
        *mut RawStgMedium,
    ) -> windows::core::HRESULT,
    query_get_data: unsafe extern "system" fn(
        *mut c_void,
        *const windows::Win32::System::Com::FORMATETC,
    ) -> windows::core::HRESULT,
    get_canonical_format_etc: unsafe extern "system" fn(
        *mut c_void,
        *const windows::Win32::System::Com::FORMATETC,
        *mut windows::Win32::System::Com::FORMATETC,
    ) -> windows::core::HRESULT,
    set_data: unsafe extern "system" fn(
        *mut c_void,
        *const windows::Win32::System::Com::FORMATETC,
        *const RawStgMedium,
        windows::core::BOOL,
    ) -> windows::core::HRESULT,
    enum_format_etc:
        unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> windows::core::HRESULT,
    d_advise: unsafe extern "system" fn(
        *mut c_void,
        *const windows::Win32::System::Com::FORMATETC,
        u32,
        *mut c_void,
        *mut u32,
    ) -> windows::core::HRESULT,
    d_unadvise: unsafe extern "system" fn(*mut c_void, u32) -> windows::core::HRESULT,
    enum_d_advise:
        unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> windows::core::HRESULT,
}

#[cfg(windows)]
#[repr(C)]
struct FileDropDataObjectRaw {
    vtable: *const RawIDataObjectVtbl,
    ref_count: AtomicU32,
    paths: Vec<PathBuf>,
}

#[cfg(windows)]
static FILE_DROP_DATA_OBJECT_VTBL: RawIDataObjectVtbl = RawIDataObjectVtbl {
    query_interface: data_obj_query_interface,
    add_ref: data_obj_add_ref,
    release: data_obj_release,
    get_data: data_obj_get_data,
    get_data_here: data_obj_get_data_here,
    query_get_data: data_obj_query_get_data,
    get_canonical_format_etc: data_obj_get_canonical_format_etc,
    set_data: data_obj_set_data,
    enum_format_etc: data_obj_enum_format_etc,
    d_advise: data_obj_d_advise,
    d_unadvise: data_obj_d_unadvise,
    enum_d_advise: data_obj_enum_d_advise,
};

#[cfg(windows)]
fn validate_hdrop_formatetc(
    pformatetc: *const windows::Win32::System::Com::FORMATETC,
) -> windows::core::HRESULT {
    use windows::Win32::Foundation::{
        DV_E_DVASPECT, DV_E_FORMATETC, DV_E_LINDEX, DV_E_TYMED, E_INVALIDARG, S_OK,
    };
    use windows::Win32::System::Com::{DVASPECT_CONTENT, TYMED_HGLOBAL};
    use windows::Win32::System::Ole::CF_HDROP;

    if pformatetc.is_null() {
        return E_INVALIDARG;
    }
    // SAFETY: Caller passed a non-null `FORMATETC` pointer per COM contract.
    let fmt = unsafe { &*pformatetc };
    if fmt.cfFormat != CF_HDROP.0 {
        return DV_E_FORMATETC;
    }
    if fmt.dwAspect != DVASPECT_CONTENT.0 {
        return DV_E_DVASPECT;
    }
    if fmt.lindex != -1 {
        return DV_E_LINDEX;
    }
    if (fmt.tymed & (TYMED_HGLOBAL.0 as u32)) == 0 {
        return DV_E_TYMED;
    }
    S_OK
}

#[cfg(windows)]
unsafe extern "system" fn data_obj_query_interface(
    this: *mut c_void,
    riid: *const windows::core::GUID,
    ppv: *mut *mut c_void,
) -> windows::core::HRESULT {
    use windows::Win32::Foundation::{E_NOINTERFACE, E_POINTER, S_OK};
    use windows::Win32::System::Com::IDataObject;
    use windows::core::{IUnknown, Interface};

    if ppv.is_null() {
        return E_POINTER;
    }
    if this.is_null() || riid.is_null() {
        // SAFETY: `ppv` was verified non-null above.
        unsafe { *ppv = std::ptr::null_mut() };
        return E_NOINTERFACE;
    }
    // SAFETY: `riid` is a valid non-null GUID pointer per COM `QueryInterface` contract.
    let iid = unsafe { *riid };
    if iid == IUnknown::IID || iid == IDataObject::IID {
        // SAFETY: `this` points to a live `FileDropDataObjectRaw` instance.
        unsafe {
            data_obj_add_ref(this);
            *ppv = this;
        }
        S_OK
    } else {
        // SAFETY: `ppv` was verified non-null above.
        unsafe { *ppv = std::ptr::null_mut() };
        E_NOINTERFACE
    }
}

#[cfg(windows)]
unsafe extern "system" fn data_obj_add_ref(this: *mut c_void) -> u32 {
    // SAFETY: `this` is a valid live `FileDropDataObjectRaw` COM pointer.
    let obj = unsafe { &*(this.cast::<FileDropDataObjectRaw>()) };
    obj.ref_count.fetch_add(1, Ordering::Relaxed) + 1
}

#[cfg(windows)]
unsafe extern "system" fn data_obj_release(this: *mut c_void) -> u32 {
    // SAFETY: `this` is a valid live `FileDropDataObjectRaw` COM pointer.
    let obj = unsafe { &*(this.cast::<FileDropDataObjectRaw>()) };
    let prev = obj.ref_count.fetch_sub(1, Ordering::Release);
    if prev == 1 {
        fence(Ordering::Acquire);
        // SAFETY: Reference count reached zero; reclaims the original `Box::into_raw` allocation.
        unsafe { drop(Box::from_raw(this.cast::<FileDropDataObjectRaw>())) };
    }
    prev.saturating_sub(1)
}

#[cfg(windows)]
unsafe extern "system" fn data_obj_get_data(
    this: *mut c_void,
    pformatetcin: *const windows::Win32::System::Com::FORMATETC,
    pmedium: *mut RawStgMedium,
) -> windows::core::HRESULT {
    use windows::Win32::Foundation::{E_OUTOFMEMORY, E_POINTER, S_OK};
    use windows::Win32::System::Com::TYMED_HGLOBAL;

    if pmedium.is_null() {
        return E_POINTER;
    }
    // SAFETY: Zero-initialize output `STGMEDIUM` before validation per COM convention.
    unsafe { *pmedium = RawStgMedium::default() };

    let check = validate_hdrop_formatetc(pformatetcin);
    if check.is_err() {
        return check;
    }

    // SAFETY: `this` is a valid live `FileDropDataObjectRaw`.
    let obj = unsafe { &*(this.cast::<FileDropDataObjectRaw>()) };
    let Ok(hglobal) = build_hdrop_hglobal(&obj.paths) else {
        return E_OUTOFMEMORY;
    };

    // SAFETY: `pmedium` was verified non-null; transfers `HGLOBAL` ownership to caller.
    unsafe {
        *pmedium = RawStgMedium {
            tymed: TYMED_HGLOBAL.0 as u32,
            data: hglobal.0,
            p_unk_for_release: std::ptr::null_mut(),
        };
    }
    S_OK
}

#[cfg(windows)]
unsafe extern "system" fn data_obj_get_data_here(
    _this: *mut c_void,
    _pformatetc: *const windows::Win32::System::Com::FORMATETC,
    _pmedium: *mut RawStgMedium,
) -> windows::core::HRESULT {
    windows::Win32::Foundation::E_NOTIMPL
}

#[cfg(windows)]
unsafe extern "system" fn data_obj_query_get_data(
    _this: *mut c_void,
    pformatetc: *const windows::Win32::System::Com::FORMATETC,
) -> windows::core::HRESULT {
    validate_hdrop_formatetc(pformatetc)
}

#[cfg(windows)]
unsafe extern "system" fn data_obj_get_canonical_format_etc(
    _this: *mut c_void,
    _pformatectin: *const windows::Win32::System::Com::FORMATETC,
    pformatetcout: *mut windows::Win32::System::Com::FORMATETC,
) -> windows::core::HRESULT {
    if !pformatetcout.is_null() {
        // SAFETY: `pformatetcout` is non-null; clear target device pointer per COM docs.
        unsafe { (*pformatetcout).ptd = std::ptr::null_mut() };
    }
    windows::Win32::Foundation::DATA_S_SAMEFORMATETC
}

#[cfg(windows)]
unsafe extern "system" fn data_obj_set_data(
    _this: *mut c_void,
    _pformatetc: *const windows::Win32::System::Com::FORMATETC,
    _pmedium: *const RawStgMedium,
    _frelease: windows::core::BOOL,
) -> windows::core::HRESULT {
    windows::Win32::Foundation::E_NOTIMPL
}

#[cfg(windows)]
unsafe extern "system" fn data_obj_enum_format_etc(
    _this: *mut c_void,
    dwdirection: u32,
    ppenum: *mut *mut c_void,
) -> windows::core::HRESULT {
    use windows::Win32::Foundation::{E_NOTIMPL, E_POINTER, S_OK};
    use windows::Win32::System::Com::{DATADIR_GET, IEnumFORMATETC};
    use windows::core::Interface;

    if ppenum.is_null() {
        return E_POINTER;
    }
    // SAFETY: `ppenum` was verified non-null above.
    unsafe { *ppenum = std::ptr::null_mut() };

    if dwdirection != DATADIR_GET.0 as u32 {
        return E_NOTIMPL;
    }

    let enumerator: IEnumFORMATETC = SingleHdropFormatEnum {
        index: AtomicUsize::new(0),
    }
    .into();
    // SAFETY: Transfers owned COM reference count into `*ppenum`.
    unsafe { *ppenum = enumerator.into_raw() };
    S_OK
}

#[cfg(windows)]
unsafe extern "system" fn data_obj_d_advise(
    _this: *mut c_void,
    _pformatetc: *const windows::Win32::System::Com::FORMATETC,
    _advf: u32,
    _padvsink: *mut c_void,
    _pdwconnection: *mut u32,
) -> windows::core::HRESULT {
    windows::Win32::Foundation::OLE_E_ADVISENOTSUPPORTED
}

#[cfg(windows)]
unsafe extern "system" fn data_obj_d_unadvise(
    _this: *mut c_void,
    _dwconnection: u32,
) -> windows::core::HRESULT {
    windows::Win32::Foundation::OLE_E_ADVISENOTSUPPORTED
}

#[cfg(windows)]
unsafe extern "system" fn data_obj_enum_d_advise(
    _this: *mut c_void,
    ppenum: *mut *mut c_void,
) -> windows::core::HRESULT {
    if !ppenum.is_null() {
        // SAFETY: `ppenum` is non-null.
        unsafe { *ppenum = std::ptr::null_mut() };
    }
    windows::Win32::Foundation::OLE_E_ADVISENOTSUPPORTED
}

/// COM `IEnumFORMATETC` enumerating the single supported `CF_HDROP` (`TYMED_HGLOBAL`) format.
#[cfg(windows)]
#[windows::core::implement(windows::Win32::System::Com::IEnumFORMATETC)]
struct SingleHdropFormatEnum {
    index: AtomicUsize,
}

#[cfg(windows)]
impl windows::Win32::System::Com::IEnumFORMATETC_Impl for SingleHdropFormatEnum_Impl {
    fn Next(
        &self,
        celt: u32,
        rgelt: *mut windows::Win32::System::Com::FORMATETC,
        pceltfetched: *mut u32,
    ) -> windows::core::HRESULT {
        use windows::Win32::Foundation::{E_INVALIDARG, S_FALSE, S_OK};
        use windows::Win32::System::Com::{DVASPECT_CONTENT, FORMATETC, TYMED_HGLOBAL};
        use windows::Win32::System::Ole::CF_HDROP;

        if rgelt.is_null() || (celt > 1 && pceltfetched.is_null()) {
            return E_INVALIDARG;
        }
        if !pceltfetched.is_null() {
            // SAFETY: `pceltfetched` is non-null.
            unsafe { *pceltfetched = 0 };
        }
        if celt == 0 {
            return S_OK;
        }

        let prev = self.index.swap(1, Ordering::AcqRel);
        if prev == 0 {
            // SAFETY: `rgelt` is valid for at least 1 `FORMATETC` since `celt >= 1`.
            unsafe {
                *rgelt = FORMATETC {
                    cfFormat: CF_HDROP.0,
                    ptd: std::ptr::null_mut(),
                    dwAspect: DVASPECT_CONTENT.0,
                    lindex: -1,
                    tymed: TYMED_HGLOBAL.0 as u32,
                };
            }
            if !pceltfetched.is_null() {
                // SAFETY: `pceltfetched` is non-null.
                unsafe { *pceltfetched = 1 };
            }
            if celt == 1 { S_OK } else { S_FALSE }
        } else {
            S_FALSE
        }
    }

    fn Skip(&self, celt: u32) -> windows::core::Result<()> {
        if celt == 0 {
            return Ok(());
        }
        let prev = self.index.swap(1, Ordering::AcqRel);
        if prev == 0 && celt == 1 {
            Ok(())
        } else {
            Err(windows::core::Error::from(
                windows::Win32::Foundation::S_FALSE,
            ))
        }
    }

    fn Reset(&self) -> windows::core::Result<()> {
        self.index.store(0, Ordering::Release);
        Ok(())
    }

    fn Clone(&self) -> windows::core::Result<windows::Win32::System::Com::IEnumFORMATETC> {
        let current = self.index.load(Ordering::Acquire);
        Ok(SingleHdropFormatEnum {
            index: AtomicUsize::new(current),
        }
        .into())
    }
}

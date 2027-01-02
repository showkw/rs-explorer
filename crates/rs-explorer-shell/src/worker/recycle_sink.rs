#[cfg(windows)]
use std::path::PathBuf;
#[cfg(windows)]
use std::sync::{Arc, Mutex};

#[cfg(windows)]
use windows::Win32::System::Com::CoTaskMemFree;
#[cfg(windows)]
use windows::Win32::System::SystemServices::SFGAO_FOLDER;
#[cfg(windows)]
use windows::Win32::UI::Shell::{
    IFileOperationProgressSink, IFileOperationProgressSink_Impl, IShellItem, SIGDN_FILESYSPATH,
};
#[cfg(windows)]
use windows::core::{HRESULT, PCWSTR, PWSTR, Ref, Result as WinResult};

#[cfg(windows)]
use crate::worker::recycle::{RecycledItem, sibling_recycle_metadata_path};

#[cfg(windows)]
fn shell_item_fs_path(item: &IShellItem) -> Option<PathBuf> {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;

    // SAFETY: `GetDisplayName` allocates a CoTaskMem UTF-16 string freed below.
    let pwstr: PWSTR = unsafe { item.GetDisplayName(SIGDN_FILESYSPATH) }.ok()?;
    if pwstr.is_null() {
        return None;
    }
    let mut len = 0usize;
    // SAFETY: `pwstr` is a valid NUL-terminated UTF-16 string allocated by Windows Shell.
    while unsafe { *pwstr.0.add(len) } != 0 && len < 32_768 {
        len += 1;
    }
    // SAFETY: Slice of `len` valid UTF-16 code units before the NUL terminator (100% lossless).
    let os = OsString::from_wide(unsafe { std::slice::from_raw_parts(pwstr.0, len) });
    // SAFETY: `pwstr` was allocated by `IShellItem::GetDisplayName`.
    unsafe { CoTaskMemFree(Some(pwstr.0.cast())) };
    (!os.is_empty()).then(|| PathBuf::from(os))
}

#[cfg(windows)]
#[windows::core::implement(IFileOperationProgressSink)]
pub(crate) struct RecycleSink {
    pub(crate) capture: bool,
    pub(crate) recycled: Arc<Mutex<Vec<RecycledItem>>>,
}

#[cfg(windows)]
impl IFileOperationProgressSink_Impl for RecycleSink_Impl {
    fn StartOperations(&self) -> WinResult<()> {
        Ok(())
    }
    fn FinishOperations(&self, _hr: HRESULT) -> WinResult<()> {
        Ok(())
    }
    fn PreRenameItem(&self, _f: u32, _i: Ref<IShellItem>, _n: &PCWSTR) -> WinResult<()> {
        Ok(())
    }
    fn PostRenameItem(
        &self,
        _f: u32,
        _i: Ref<IShellItem>,
        _n: &PCWSTR,
        _hr: HRESULT,
        _new: Ref<IShellItem>,
    ) -> WinResult<()> {
        Ok(())
    }
    fn PreMoveItem(
        &self,
        _f: u32,
        _i: Ref<IShellItem>,
        _d: Ref<IShellItem>,
        _n: &PCWSTR,
    ) -> WinResult<()> {
        Ok(())
    }
    fn PostMoveItem(
        &self,
        _f: u32,
        _i: Ref<IShellItem>,
        _d: Ref<IShellItem>,
        _n: &PCWSTR,
        _hr: HRESULT,
        _new: Ref<IShellItem>,
    ) -> WinResult<()> {
        Ok(())
    }
    fn PreCopyItem(
        &self,
        _f: u32,
        _i: Ref<IShellItem>,
        _d: Ref<IShellItem>,
        _n: &PCWSTR,
    ) -> WinResult<()> {
        Ok(())
    }
    fn PostCopyItem(
        &self,
        _f: u32,
        _i: Ref<IShellItem>,
        _d: Ref<IShellItem>,
        _n: &PCWSTR,
        _hr: HRESULT,
        _new: Ref<IShellItem>,
    ) -> WinResult<()> {
        Ok(())
    }
    fn PreDeleteItem(&self, _f: u32, _i: Ref<IShellItem>) -> WinResult<()> {
        Ok(())
    }
    fn PostDeleteItem(
        &self,
        _dwflags: u32,
        psiitem: Ref<IShellItem>,
        hrdelete: HRESULT,
        psinewlycreated: Ref<IShellItem>,
    ) -> WinResult<()> {
        if !self.capture || hrdelete.is_err() {
            return Ok(());
        }
        if let (Some(orig), Some(created)) = (psiitem.as_ref(), psinewlycreated.as_ref())
            && let (Some(original_path), Some(recycled_path)) =
                (shell_item_fs_path(orig), shell_item_fs_path(created))
            && sibling_recycle_metadata_path(&recycled_path).is_some()
        {
            // SAFETY: `GetAttributes` queries `SFGAO_FOLDER` on a valid `IShellItem`.
            let is_dir = unsafe { orig.GetAttributes(SFGAO_FOLDER) }
                .is_ok_and(|attrs| (attrs & SFGAO_FOLDER).0 != 0);
            self.recycled
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(RecycledItem {
                    original_path,
                    recycled_path,
                    is_dir,
                });
        }
        Ok(())
    }
    fn PreNewItem(&self, _f: u32, _d: Ref<IShellItem>, _n: &PCWSTR) -> WinResult<()> {
        Ok(())
    }
    fn PostNewItem(
        &self,
        _f: u32,
        _d: Ref<IShellItem>,
        _n: &PCWSTR,
        _t: &PCWSTR,
        _a: u32,
        _hr: HRESULT,
        _new: Ref<IShellItem>,
    ) -> WinResult<()> {
        Ok(())
    }
    fn UpdateProgress(&self, _t: u32, _s: u32) -> WinResult<()> {
        Ok(())
    }
    fn ResetTimer(&self) -> WinResult<()> {
        Ok(())
    }
    fn PauseTimer(&self) -> WinResult<()> {
        Ok(())
    }
    fn ResumeTimer(&self) -> WinResult<()> {
        Ok(())
    }
}

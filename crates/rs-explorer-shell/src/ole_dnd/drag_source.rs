//! COM `IDropSource` and outgoing `DoDragDrop` file drag entry point.

use std::path::PathBuf;

use super::OleDropEffect;
#[cfg(windows)]
use super::{OleInitGuard, data_object};
use crate::ShellError;

/// COM `IDropSource` used by outgoing `DoDragDrop` file drags.
#[cfg(windows)]
#[windows::core::implement(windows::Win32::System::Ole::IDropSource)]
struct FileDropSource;

#[cfg(windows)]
impl windows::Win32::System::Ole::IDropSource_Impl for FileDropSource_Impl {
    fn QueryContinueDrag(
        &self,
        fescapepressed: windows::core::BOOL,
        grfkeystate: windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS,
    ) -> windows::core::HRESULT {
        use windows::Win32::Foundation::{DRAGDROP_S_CANCEL, DRAGDROP_S_DROP, S_OK};
        use windows::Win32::System::SystemServices::{MK_LBUTTON, MK_RBUTTON};

        let both_buttons = MK_LBUTTON.0 | MK_RBUTTON.0;
        if fescapepressed.as_bool() || (grfkeystate.0 & both_buttons) == both_buttons {
            return DRAGDROP_S_CANCEL;
        }
        if (grfkeystate.0 & both_buttons) == 0 {
            return DRAGDROP_S_DROP;
        }
        S_OK
    }

    fn GiveFeedback(
        &self,
        _dweffect: windows::Win32::System::Ole::DROPEFFECT,
    ) -> windows::core::HRESULT {
        windows::Win32::Foundation::DRAGDROP_S_USEDEFAULTCURSORS
    }
}

/// Start a native Windows OLE outgoing file drag (`DoDragDrop`) with `CF_HDROP` (`TYMED_HGLOBAL`)
/// on the current STA thread, returning the final accepted drop effect.
#[cfg(windows)]
pub fn start_ole_drag_files(paths: Vec<PathBuf>) -> Result<OleDropEffect, ShellError> {
    use windows::Win32::Foundation::{DRAGDROP_S_CANCEL, DRAGDROP_S_DROP};
    use windows::Win32::System::Ole::{
        DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_MOVE, DROPEFFECT_NONE, DoDragDrop,
        IDropSource,
    };

    if paths.is_empty() {
        return Ok(OleDropEffect::None);
    }

    let _ole_guard = OleInitGuard::init()?;
    let _internal_drag = super::drop_zones::InternalDragGuard::enter(&paths);
    let data_obj = data_object::create_file_drop_data_object(paths);
    let drop_source: IDropSource = FileDropSource.into();
    let allowed = DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK;
    let mut final_effect = DROPEFFECT_NONE;

    // SAFETY: OLE is initialized on this STA thread; `data_obj` and `drop_source` are valid COM
    // interfaces, and `final_effect` is valid stack storage.
    let hr = unsafe { DoDragDrop(&data_obj, &drop_source, allowed, &mut final_effect) };
    if hr == DRAGDROP_S_DROP {
        Ok(OleDropEffect::from_win32(final_effect))
    } else if hr == DRAGDROP_S_CANCEL {
        Ok(OleDropEffect::None)
    } else if hr.is_err() {
        Err(ShellError::Windows(format!(
            "启动 OLE 拖出操作失败 (HRESULT=0x{:08X})",
            hr.0 as u32
        )))
    } else {
        Ok(OleDropEffect::from_win32(DROPEFFECT(final_effect.0)))
    }
}

#[cfg(not(windows))]
pub fn start_ole_drag_files(_paths: Vec<PathBuf>) -> Result<OleDropEffect, ShellError> {
    Ok(OleDropEffect::None)
}

pub mod data_object;
pub mod hdrop;
#[cfg(test)]
mod tests;

use crossbeam_channel::Sender;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use crate::ShellError;

#[cfg(windows)]
pub use hdrop::{build_hdrop_hglobal, extract_hdrop_files_from_hglobal};

/// Win32 modifier key bitmask constants shared across platform-neutral pure helpers and tests.
pub const KEY_SHIFT: u32 = 0x0004;
pub const KEY_CONTROL: u32 = 0x0008;
pub const KEY_ALT: u32 = 0x0020;

/// Win32 `DROPEFFECT_*` bitmask constants.
pub const EFFECT_NONE: u32 = 0;
pub const EFFECT_COPY: u32 = 1;
pub const EFFECT_MOVE: u32 = 2;
pub const EFFECT_LINK: u32 = 4;

/// High-level Windows OLE drag-and-drop effect matching `DROPEFFECT_*`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OleDropEffect {
    None,
    Copy,
    Move,
    Link,
}

impl OleDropEffect {
    #[must_use]
    pub const fn to_raw(self) -> u32 {
        match self {
            Self::None => EFFECT_NONE,
            Self::Copy => EFFECT_COPY,
            Self::Move => EFFECT_MOVE,
            Self::Link => EFFECT_LINK,
        }
    }

    #[must_use]
    pub const fn from_raw(raw: u32) -> Self {
        if (raw & EFFECT_MOVE) != 0 {
            Self::Move
        } else if (raw & EFFECT_COPY) != 0 {
            Self::Copy
        } else if (raw & EFFECT_LINK) != 0 {
            Self::Link
        } else {
            Self::None
        }
    }

    #[cfg(windows)]
    #[must_use]
    pub(crate) const fn to_win32(self) -> windows::Win32::System::Ole::DROPEFFECT {
        windows::Win32::System::Ole::DROPEFFECT(self.to_raw())
    }

    #[cfg(windows)]
    #[must_use]
    pub(crate) const fn from_win32(effect: windows::Win32::System::Ole::DROPEFFECT) -> Self {
        Self::from_raw(effect.0)
    }
}

/// Non-blocking drag-and-drop events forwarded from COM `IDropTarget` to the UI layer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OleDropEvent {
    DragEnter {
        files: Vec<PathBuf>,
        effect: OleDropEffect,
        x: i32,
        y: i32,
    },
    DragOver {
        effect: OleDropEffect,
        x: i32,
        y: i32,
    },
    DragLeave,
    Drop {
        files: Vec<PathBuf>,
        effect: OleDropEffect,
        x: i32,
        y: i32,
    },
}

/// Compute the effective Windows Explorer OLE drop action from keyboard modifiers (`grfKeyState`),
/// source-advertised `allowed_effects` (`DROPEFFECT_*`), and whether source and destination live
/// on the same volume.
///
/// Modifier precedence matches native Windows File Explorer:
/// - `Ctrl + Shift` or `Alt` -> `Link`
/// - `Ctrl` -> `Copy`
/// - `Shift` -> `Move`
/// - No modifier -> `Move` on same volume, `Copy` across volumes (falling back to any remaining
///   allowed effect).
///
/// Explicit modifier requests are strictly masked against `allowed_effects`.
#[must_use]
pub fn compute_drop_effect(
    key_state: u32,
    allowed_effects: u32,
    same_volume: bool,
) -> OleDropEffect {
    let allowed = allowed_effects & (EFFECT_COPY | EFFECT_MOVE | EFFECT_LINK);
    if allowed == EFFECT_NONE {
        return OleDropEffect::None;
    }

    let ctrl = (key_state & KEY_CONTROL) != 0;
    let shift = (key_state & KEY_SHIFT) != 0;
    let alt = (key_state & KEY_ALT) != 0;

    if alt || (ctrl && shift) {
        return if (allowed & EFFECT_LINK) != 0 {
            OleDropEffect::Link
        } else {
            OleDropEffect::None
        };
    }

    if ctrl {
        return if (allowed & EFFECT_COPY) != 0 {
            OleDropEffect::Copy
        } else {
            OleDropEffect::None
        };
    }

    if shift {
        return if (allowed & EFFECT_MOVE) != 0 {
            OleDropEffect::Move
        } else {
            OleDropEffect::None
        };
    }

    let preference = if same_volume {
        [
            OleDropEffect::Move,
            OleDropEffect::Copy,
            OleDropEffect::Link,
        ]
    } else {
        [
            OleDropEffect::Copy,
            OleDropEffect::Move,
            OleDropEffect::Link,
        ]
    };

    for candidate in preference {
        if (allowed & candidate.to_raw()) != 0 {
            return candidate;
        }
    }
    OleDropEffect::None
}

/// Pure lexical volume comparison with zero filesystem I/O.
/// Recognizes drive-letter roots (`C:\...`, `\\?\C:\...`) and UNC shares (`\\server\share\...`).
#[must_use]
pub fn same_volume_lexical(a: &Path, b: &Path) -> bool {
    match (lexical_volume_key(a), lexical_volume_key(b)) {
        (Some(va), Some(vb)) => va == vb,
        _ => false,
    }
}

fn lexical_volume_key(path: &Path) -> Option<String> {
    let raw = path.to_string_lossy();
    let trimmed = raw.trim();
    if let Some(rest) = trimmed
        .strip_prefix(r"\\?\UNC\")
        .or_else(|| trimmed.strip_prefix(r"\\.\UNC\"))
    {
        return unc_share_key(rest);
    }
    let normalized = trimmed
        .strip_prefix(r"\\?\")
        .or_else(|| trimmed.strip_prefix(r"\\.\"))
        .unwrap_or(trimmed);

    if let Some(rest) = normalized.strip_prefix(r"\\") {
        return unc_share_key(rest);
    }

    let bytes = normalized.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return Some(format!("{}:", (bytes[0] as char).to_ascii_lowercase()));
    }
    None
}

fn unc_share_key(after_slashes: &str) -> Option<String> {
    let mut parts = after_slashes
        .split(['\\', '/'])
        .filter(|segment| !segment.is_empty());
    let server = parts.next()?;
    let share = parts.next()?;
    Some(format!(
        "\\\\{}\\{}",
        server.to_ascii_lowercase(),
        share.to_ascii_lowercase()
    ))
}

#[cfg(windows)]
struct OleInitGuard(bool);

#[cfg(windows)]
impl OleInitGuard {
    fn init() -> Result<Self, ShellError> {
        use windows::Win32::System::Ole::OleInitialize;
        // SAFETY: Initializes OLE on this STA thread; both `S_OK` and `S_FALSE` return `Ok(())`
        // and require a matching `OleUninitialize` call on drop.
        unsafe { OleInitialize(None) }
            .map(|()| Self(true))
            .map_err(|e| ShellError::Windows(format!("初始化 OLE 拖拽环境失败: {e}")))
    }
}

#[cfg(windows)]
impl Drop for OleInitGuard {
    fn drop(&mut self) {
        if self.0 {
            use windows::Win32::System::Ole::OleUninitialize;
            // SAFETY: Balances the successful `OleInitialize` on the same STA thread.
            unsafe { OleUninitialize() };
        }
    }
}

#[derive(Default)]
pub(crate) struct ActiveDragState {
    has_files: bool,
    first_file: Option<PathBuf>,
}

/// Real Windows COM `IDropTarget` implementation forwarding `CF_HDROP` events over a non-blocking
/// channel without performing any disk I/O or UI work inside OLE callbacks.
#[cfg(windows)]
#[windows::core::implement(windows::Win32::System::Ole::IDropTarget)]
pub(crate) struct ExplorerDropTarget {
    pub(crate) tx: Sender<OleDropEvent>,
    pub(crate) target_dir: Arc<Mutex<Option<PathBuf>>>,
    pub(crate) drag_state: Mutex<ActiveDragState>,
}

#[cfg(windows)]
impl ExplorerDropTarget {
    fn compute_same_volume(&self, sample_file: Option<&Path>) -> bool {
        let Some(src) = sample_file else {
            return false;
        };
        let guard = self.target_dir.lock().unwrap_or_else(|e| e.into_inner());
        guard
            .as_deref()
            .is_some_and(|dst| same_volume_lexical(src, dst))
    }
}

#[cfg(windows)]
impl windows::Win32::System::Ole::IDropTarget_Impl for ExplorerDropTarget_Impl {
    fn DragEnter(
        &self,
        pdataobj: windows::core::Ref<windows::Win32::System::Com::IDataObject>,
        grfkeystate: windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS,
        pt: &windows::Win32::Foundation::POINTL,
        pdweffect: *mut windows::Win32::System::Ole::DROPEFFECT,
    ) -> windows::core::Result<()> {
        use windows::Win32::Foundation::E_INVALIDARG;
        use windows::Win32::System::Ole::DROPEFFECT_NONE;

        if pdweffect.is_null() {
            return Err(E_INVALIDARG.into());
        }
        // SAFETY: `pdweffect` is non-null per OLE `IDropTarget::DragEnter` contract.
        let allowed = unsafe { (*pdweffect).0 };

        let files = pdataobj
            .as_ref()
            .map(hdrop::extract_hdrop_files_from_data_object)
            .unwrap_or_default();

        if files.is_empty() {
            let mut state = self.drag_state.lock().unwrap_or_else(|e| e.into_inner());
            state.has_files = false;
            state.first_file = None;
            // SAFETY: `pdweffect` was verified non-null above.
            unsafe { *pdweffect = DROPEFFECT_NONE };
            return Ok(());
        }

        let same_vol = self.compute_same_volume(files.first().map(PathBuf::as_path));
        let effect = compute_drop_effect(grfkeystate.0, allowed, same_vol);
        {
            let mut state = self.drag_state.lock().unwrap_or_else(|e| e.into_inner());
            state.has_files = true;
            state.first_file = files.first().cloned();
        }
        // SAFETY: `pdweffect` was verified non-null above.
        unsafe { *pdweffect = effect.to_win32() };

        let _ = self.tx.try_send(OleDropEvent::DragEnter {
            files,
            effect,
            x: pt.x,
            y: pt.y,
        });
        Ok(())
    }

    fn DragOver(
        &self,
        grfkeystate: windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS,
        pt: &windows::Win32::Foundation::POINTL,
        pdweffect: *mut windows::Win32::System::Ole::DROPEFFECT,
    ) -> windows::core::Result<()> {
        use windows::Win32::Foundation::E_INVALIDARG;
        use windows::Win32::System::Ole::DROPEFFECT_NONE;

        if pdweffect.is_null() {
            return Err(E_INVALIDARG.into());
        }
        // SAFETY: `pdweffect` is non-null per OLE `IDropTarget::DragOver` contract.
        let allowed = unsafe { (*pdweffect).0 };

        let (has_files, first_file) = {
            let state = self.drag_state.lock().unwrap_or_else(|e| e.into_inner());
            (state.has_files, state.first_file.clone())
        };
        if !has_files {
            // SAFETY: `pdweffect` was verified non-null above.
            unsafe { *pdweffect = DROPEFFECT_NONE };
            return Ok(());
        }

        let same_vol = self.compute_same_volume(first_file.as_deref());
        let effect = compute_drop_effect(grfkeystate.0, allowed, same_vol);
        // SAFETY: `pdweffect` was verified non-null above.
        unsafe { *pdweffect = effect.to_win32() };

        let _ = self.tx.try_send(OleDropEvent::DragOver {
            effect,
            x: pt.x,
            y: pt.y,
        });
        Ok(())
    }

    fn DragLeave(&self) -> windows::core::Result<()> {
        {
            let mut state = self.drag_state.lock().unwrap_or_else(|e| e.into_inner());
            state.has_files = false;
            state.first_file = None;
        }
        let _ = self.tx.try_send(OleDropEvent::DragLeave);
        Ok(())
    }

    fn Drop(
        &self,
        pdataobj: windows::core::Ref<windows::Win32::System::Com::IDataObject>,
        grfkeystate: windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS,
        pt: &windows::Win32::Foundation::POINTL,
        pdweffect: *mut windows::Win32::System::Ole::DROPEFFECT,
    ) -> windows::core::Result<()> {
        use windows::Win32::Foundation::E_INVALIDARG;
        use windows::Win32::System::Ole::DROPEFFECT_NONE;

        if pdweffect.is_null() {
            return Err(E_INVALIDARG.into());
        }
        // SAFETY: `pdweffect` is non-null per OLE `IDropTarget::Drop` contract.
        let allowed = unsafe { (*pdweffect).0 };

        {
            let mut state = self.drag_state.lock().unwrap_or_else(|e| e.into_inner());
            state.has_files = false;
            state.first_file = None;
        }

        let files = pdataobj
            .as_ref()
            .map(hdrop::extract_hdrop_files_from_data_object)
            .unwrap_or_default();
        if files.is_empty() {
            // SAFETY: `pdweffect` was verified non-null above.
            unsafe { *pdweffect = DROPEFFECT_NONE };
            return Ok(());
        }

        let same_vol = self.compute_same_volume(files.first().map(PathBuf::as_path));
        let effect = compute_drop_effect(grfkeystate.0, allowed, same_vol);
        // SAFETY: `pdweffect` was verified non-null above.
        unsafe { *pdweffect = effect.to_win32() };

        let _ = self.tx.try_send(OleDropEvent::Drop {
            files,
            effect,
            x: pt.x,
            y: pt.y,
        });
        Ok(())
    }
}

/// RAII guard managing `RegisterDragDrop(hwnd, &target)` and guaranteeing `RevokeDragDrop(hwnd)`
/// before `OleUninitialize` runs on drop.
pub struct OleDropTargetGuard {
    hwnd: isize,
    target_dir: Arc<Mutex<Option<PathBuf>>>,
    registered: bool,
    #[cfg(windows)]
    _ole_guard: OleInitGuard,
}

impl OleDropTargetGuard {
    /// Register an OLE `IDropTarget` on `hwnd_raw` forwarding `CF_HDROP` events to `tx`.
    /// Must be called on the STA thread owning `hwnd_raw`.
    pub fn register(hwnd_raw: isize, tx: Sender<OleDropEvent>) -> Result<Self, ShellError> {
        Self::register_with_target_dir(hwnd_raw, None, tx)
    }

    /// Register an OLE `IDropTarget` on `hwnd_raw` with an initial active directory for lexical
    /// same-volume Copy/Move default calculation.
    #[cfg(windows)]
    pub fn register_with_target_dir(
        hwnd_raw: isize,
        target_dir: Option<PathBuf>,
        tx: Sender<OleDropEvent>,
    ) -> Result<Self, ShellError> {
        use std::ffi::c_void;
        use windows::Win32::Foundation::HWND;
        use windows::Win32::System::Ole::{IDropTarget, RegisterDragDrop};

        if hwnd_raw == 0 {
            return Err(ShellError::Validation(
                "无效的窗口句柄 (HWND=0)".to_string(),
            ));
        }

        let ole_guard = OleInitGuard::init()?;
        let shared_dir = Arc::new(Mutex::new(target_dir));
        let target: IDropTarget = ExplorerDropTarget {
            tx,
            target_dir: Arc::clone(&shared_dir),
            drag_state: Mutex::new(ActiveDragState::default()),
        }
        .into();

        let hwnd = HWND(hwnd_raw as *mut c_void);
        // SAFETY: `hwnd` is a non-null window handle on this OLE-initialized STA thread and
        // `target` is a valid COM `IDropTarget` retained by Windows until `RevokeDragDrop`.
        unsafe { RegisterDragDrop(hwnd, &target) }
            .map_err(|e| ShellError::Windows(format!("注册 OLE 拖放目标失败: {e}")))?;

        Ok(Self {
            hwnd: hwnd_raw,
            target_dir: shared_dir,
            registered: true,
            _ole_guard: ole_guard,
        })
    }

    #[cfg(not(windows))]
    pub fn register_with_target_dir(
        hwnd_raw: isize,
        target_dir: Option<PathBuf>,
        _tx: Sender<OleDropEvent>,
    ) -> Result<Self, ShellError> {
        Ok(Self {
            hwnd: hwnd_raw,
            target_dir: Arc::new(Mutex::new(target_dir)),
            registered: false,
        })
    }

    /// Update the active directory path used for lexical same-volume Move vs cross-volume Copy.
    pub fn set_target_dir(&self, dir: Option<PathBuf>) {
        let mut guard = self.target_dir.lock().unwrap_or_else(|e| e.into_inner());
        *guard = dir;
    }

    #[must_use]
    pub const fn hwnd(&self) -> isize {
        self.hwnd
    }
}

impl Drop for OleDropTargetGuard {
    fn drop(&mut self) {
        #[cfg(windows)]
        if self.registered && self.hwnd != 0 {
            use std::ffi::c_void;
            use windows::Win32::Foundation::HWND;
            use windows::Win32::System::Ole::RevokeDragDrop;

            let hwnd = HWND(self.hwnd as *mut c_void);
            // SAFETY: Matches successful `RegisterDragDrop` while `_ole_guard` is still alive.
            let _ = unsafe { RevokeDragDrop(hwnd) };
            self.registered = false;
        }
    }
}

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

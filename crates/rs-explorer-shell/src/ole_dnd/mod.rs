pub mod data_object;
mod drag_source;
pub mod drop_zones;
pub mod hdrop;
#[cfg(test)]
mod tests;

pub use drag_source::start_ole_drag_files;
#[cfg(windows)]
pub(crate) use drop_zones::OleInitGuard;
pub use drop_zones::{
    DropTargetLayout, OleDropZone, is_valid_drop_destination, is_valid_drop_destination_strict,
    resolve_drop_target_dir, same_volume_lexical,
};
pub use hdrop::complete_async_ole_drop;

use crossbeam_channel::Sender;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use crate::ShellError;

#[cfg(windows)]
pub use hdrop::{
    MAX_HDROP_FILES, build_hdrop_hglobal, extract_hdrop_files_checked,
    extract_hdrop_files_from_hglobal,
};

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
        target_dir: PathBuf,
        effect: OleDropEffect,
        x: i32,
        y: i32,
        async_op_id: Option<u64>,
    },
    DropError(String),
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

#[derive(Default)]
pub(crate) struct ActiveDragState {
    has_files: bool,
    hovered_dir: Option<PathBuf>,
    cached_check: Option<(PathBuf, u32, u32, OleDropEffect)>,
}

#[cfg(windows)]
#[windows::core::implement(windows::Win32::System::Ole::IDropTarget)]
pub(crate) struct ExplorerDropTarget {
    pub(crate) hwnd: windows::Win32::Foundation::HWND,
    pub(crate) tx: Sender<OleDropEvent>,
    pub(crate) layout: Arc<Mutex<DropTargetLayout>>,
    pub(crate) drag_state: Mutex<ActiveDragState>,
}

#[cfg(windows)]
impl ExplorerDropTarget {
    fn resolve_target_at(&self, screen_x: i32, screen_y: i32) -> Option<PathBuf> {
        let layout = self.layout.lock().unwrap_or_else(|e| e.into_inner());
        if !layout.zones.is_empty()
            && !self.hwnd.0.is_null()
            && let Some((lx, ly)) = drop_zones::screen_to_logical_client(
                self.hwnd,
                screen_x,
                screen_y,
                layout.scale_factor,
            )
        {
            return resolve_drop_target_dir(&layout, lx, ly);
        }
        layout.default_dir.clone()
    }

    fn compute_effect_for_target(
        &self,
        key_state: u32,
        allowed: u32,
        target_dir: &Path,
        use_cache: bool,
    ) -> OleDropEffect {
        if use_cache {
            let st = self.drag_state.lock().unwrap_or_else(|e| e.into_inner());
            if let Some((ref dir, ks, al, eff)) = st.cached_check
                && ks == key_state
                && al == allowed
                && dir == target_dir
            {
                return eff;
            }
        }
        let eff = if let Some(snap) = drop_zones::active_internal_drag() {
            let candidate =
                compute_drop_effect(key_state, allowed, snap.same_volume_as(target_dir));
            if snap.is_valid_destination(target_dir, candidate) {
                candidate
            } else {
                OleDropEffect::None
            }
        } else {
            compute_drop_effect(key_state, allowed, false)
        };
        if use_cache {
            self.drag_state
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .cached_check = Some((target_dir.to_path_buf(), key_state, allowed, eff));
        }
        eff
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
        if pdweffect.is_null() {
            return Err(E_INVALIDARG.into());
        }
        // SAFETY: `pdweffect` is non-null per OLE `IDropTarget::DragEnter` contract.
        let allowed = unsafe { (*pdweffect).0 };
        let has_files = pdataobj.as_ref().is_some_and(hdrop::data_object_has_hdrop);
        let target_dir = if has_files {
            self.resolve_target_at(pt.x, pt.y)
        } else {
            None
        };
        let effect = match target_dir.as_deref() {
            Some(dir) => self.compute_effect_for_target(grfkeystate.0, allowed, dir, false),
            None => OleDropEffect::None,
        };
        {
            let mut st = self.drag_state.lock().unwrap_or_else(|e| e.into_inner());
            st.has_files = has_files;
            st.cached_check = target_dir
                .as_ref()
                .map(|d| (d.clone(), grfkeystate.0, allowed, effect));
            st.hovered_dir = (effect != OleDropEffect::None)
                .then_some(target_dir)
                .flatten();
        }
        // SAFETY: `pdweffect` was verified non-null above.
        unsafe { *pdweffect = effect.to_win32() };
        let _ = self.tx.try_send(OleDropEvent::DragEnter {
            files: Vec::new(),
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
        if pdweffect.is_null() {
            return Err(E_INVALIDARG.into());
        }
        // SAFETY: `pdweffect` is non-null per OLE `IDropTarget::DragOver` contract.
        let allowed = unsafe { (*pdweffect).0 };
        let has_files = self
            .drag_state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .has_files;
        let target_dir = if has_files {
            self.resolve_target_at(pt.x, pt.y)
        } else {
            None
        };
        let effect = match target_dir.as_deref() {
            Some(dir) => self.compute_effect_for_target(grfkeystate.0, allowed, dir, true),
            None => OleDropEffect::None,
        };
        self.drag_state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .hovered_dir = (effect != OleDropEffect::None)
            .then_some(target_dir)
            .flatten();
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
        let mut st = self.drag_state.lock().unwrap_or_else(|e| e.into_inner());
        st.has_files = false;
        st.hovered_dir = None;
        st.cached_check = None;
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
            let mut st = self.drag_state.lock().unwrap_or_else(|e| e.into_inner());
            st.has_files = false;
            st.hovered_dir = None;
            st.cached_check = None;
        }
        let Some(target_dir) = self.resolve_target_at(pt.x, pt.y) else {
            // SAFETY: `pdweffect` was verified non-null above.
            unsafe { *pdweffect = DROPEFFECT_NONE };
            let _ = self.tx.try_send(OleDropEvent::DragLeave);
            return Ok(());
        };
        let effect = self.compute_effect_for_target(grfkeystate.0, allowed, &target_dir, false);
        if effect == OleDropEffect::None {
            // SAFETY: `pdweffect` was verified non-null above.
            unsafe { *pdweffect = DROPEFFECT_NONE };
            let _ = self.tx.try_send(OleDropEvent::DragLeave);
            return Ok(());
        }
        let Some(obj) = pdataobj
            .as_ref()
            .filter(|o| hdrop::data_object_has_hdrop(o))
        else {
            // SAFETY: `pdweffect` was verified non-null above.
            unsafe { *pdweffect = DROPEFFECT_NONE };
            let _ = self.tx.try_send(OleDropEvent::DragLeave);
            return Ok(());
        };
        if hdrop::try_start_async_hdrop_drop(
            obj,
            target_dir.clone(),
            effect,
            pt.x,
            pt.y,
            self.tx.clone(),
        ) {
            // SAFETY: `pdweffect` was verified non-null above; `DROPEFFECT_NONE` prevents premature deletion.
            unsafe { *pdweffect = DROPEFFECT_NONE };
            return Ok(());
        }
        let files = match hdrop::extract_hdrop_files_from_data_object(obj) {
            Ok(list) if !list.is_empty() => list,
            Ok(_) => {
                // SAFETY: `pdweffect` was verified non-null above.
                unsafe { *pdweffect = DROPEFFECT_NONE };
                let _ = self.tx.try_send(OleDropEvent::DragLeave);
                return Ok(());
            }
            Err(err) => {
                // SAFETY: `pdweffect` was verified non-null above.
                unsafe { *pdweffect = DROPEFFECT_NONE };
                let _ = self.tx.try_send(OleDropEvent::DropError(err.to_string()));
                return Ok(());
            }
        };
        // Pure lexical validation on the window STA thread (zero disk I/O); real-path canonical
        // verification runs asynchronously off the UI thread before transfer/shortcut execution.
        if !is_valid_drop_destination(&files, &target_dir, effect) {
            // SAFETY: `pdweffect` was verified non-null above.
            unsafe { *pdweffect = DROPEFFECT_NONE };
            let _ = self.tx.try_send(OleDropEvent::DragLeave);
            return Ok(());
        }

        if self
            .tx
            .try_send(OleDropEvent::Drop {
                files,
                target_dir,
                effect,
                x: pt.x,
                y: pt.y,
                async_op_id: None,
            })
            .is_err()
        {
            // SAFETY: `pdweffect` was verified non-null above.
            unsafe { *pdweffect = DROPEFFECT_NONE };
            return Ok(());
        }
        // Microsoft Optimized Move protocol: `TransferManager` moves the files asynchronously
        // itself, so NEVER report `DROPEFFECT_MOVE` back to the OLE source.
        let reported = match effect {
            OleDropEffect::Move => DROPEFFECT_NONE,
            other => other.to_win32(),
        };
        // SAFETY: `pdweffect` was verified non-null above.
        unsafe { *pdweffect = reported };
        Ok(())
    }
}

/// RAII guard managing `RegisterDragDrop(hwnd, &target)` and guaranteeing `RevokeDragDrop(hwnd)`
/// before `OleUninitialize` runs on drop.
pub struct OleDropTargetGuard {
    hwnd: isize,
    layout: Arc<Mutex<DropTargetLayout>>,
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
    /// same-volume Copy/Move default calculation and sub-zone hit-testing.
    #[cfg(windows)]
    pub fn register_with_target_dir(
        hwnd_raw: isize,
        target_dir: Option<PathBuf>,
        tx: Sender<OleDropEvent>,
    ) -> Result<Self, ShellError> {
        use std::ffi::c_void;
        use windows::Win32::Foundation::{DRAGDROP_E_ALREADYREGISTERED, HWND};
        use windows::Win32::System::Ole::{IDropTarget, RegisterDragDrop, RevokeDragDrop};

        if hwnd_raw == 0 {
            return Err(ShellError::Validation(
                "无效的窗口句柄 (HWND=0)".to_string(),
            ));
        }

        let ole_guard = OleInitGuard::init()?;
        let hwnd = HWND(hwnd_raw as *mut c_void);
        let shared_layout = Arc::new(Mutex::new(DropTargetLayout {
            default_dir: target_dir,
            scale_factor: 1.0,
            zones: Vec::new(),
        }));
        let target: IDropTarget = ExplorerDropTarget {
            hwnd,
            tx,
            layout: Arc::clone(&shared_layout),
            drag_state: Mutex::new(ActiveDragState::default()),
        }
        .into();

        // SAFETY: `hwnd` is a valid window on this STA thread; replace GPUI's generic handler if already bound.
        let reg = unsafe { RegisterDragDrop(hwnd, &target) };
        let reg = match reg {
            Err(e) if e.code() == DRAGDROP_E_ALREADYREGISTERED => {
                // SAFETY: Revokes prior generic handler before attaching Explorer's `IDropTarget`.
                let _ = unsafe { RevokeDragDrop(hwnd) };
                // SAFETY: `hwnd` and `target` remain valid on this OLE STA thread.
                unsafe { RegisterDragDrop(hwnd, &target) }
            }
            other => other,
        };
        reg.map_err(|e| ShellError::Windows(format!("注册 OLE 拖放目标失败: {e}")))?;

        Ok(Self {
            hwnd: hwnd_raw,
            layout: shared_layout,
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
            layout: Arc::new(Mutex::new(DropTargetLayout {
                default_dir: target_dir,
                scale_factor: 1.0,
                zones: Vec::new(),
            })),
            registered: false,
        })
    }

    /// Update the active directory path used when dropping onto open window background.
    pub fn set_target_dir(&self, dir: Option<PathBuf>) {
        let mut guard = self.layout.lock().unwrap_or_else(|e| e.into_inner());
        guard.default_dir = dir;
    }

    /// Shared handle updated each paint frame with visible subfolder/sidebar/breadcrumb/tab bounds.
    #[must_use]
    pub fn shared_layout(&self) -> Arc<Mutex<DropTargetLayout>> {
        Arc::clone(&self.layout)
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

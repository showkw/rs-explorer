use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use super::*;

#[test]
fn computes_drop_effects_for_modifiers_volumes_and_masks() {
    let all = EFFECT_COPY | EFFECT_MOVE | EFFECT_LINK;

    assert_eq!(compute_drop_effect(0, all, true), OleDropEffect::Move);
    assert_eq!(compute_drop_effect(0, all, false), OleDropEffect::Copy);
    assert_eq!(
        compute_drop_effect(0, EFFECT_COPY, true),
        OleDropEffect::Copy
    );
    assert_eq!(
        compute_drop_effect(0, EFFECT_MOVE, false),
        OleDropEffect::Move
    );
    assert_eq!(
        compute_drop_effect(0, EFFECT_LINK, true),
        OleDropEffect::Link
    );
    assert_eq!(
        compute_drop_effect(0, EFFECT_NONE, true),
        OleDropEffect::None
    );

    // Explicit modifiers: Ctrl -> Copy, Shift -> Move, Alt / Ctrl+Shift -> Link.
    assert_eq!(
        compute_drop_effect(KEY_CONTROL, all, true),
        OleDropEffect::Copy
    );
    assert_eq!(
        compute_drop_effect(KEY_SHIFT, all, false),
        OleDropEffect::Move
    );
    assert_eq!(compute_drop_effect(KEY_ALT, all, true), OleDropEffect::Link);
    assert_eq!(
        compute_drop_effect(KEY_CONTROL | KEY_SHIFT, all, false),
        OleDropEffect::Link
    );

    // Masking against `allowed_effects` rejects disallowed explicit requests.
    assert_eq!(
        compute_drop_effect(KEY_CONTROL, EFFECT_MOVE, true),
        OleDropEffect::None
    );
    assert_eq!(
        compute_drop_effect(KEY_SHIFT, EFFECT_COPY, false),
        OleDropEffect::None
    );
    assert_eq!(
        compute_drop_effect(KEY_ALT, EFFECT_COPY | EFFECT_MOVE, true),
        OleDropEffect::None
    );
}

#[test]
fn lexical_volume_comparison_handles_drives_extended_paths_and_unc() {
    assert!(same_volume_lexical(
        Path::new(r"C:\Contoso\a.txt"),
        Path::new(r"c:\other\b.txt")
    ));
    assert!(same_volume_lexical(
        Path::new(r"\\?\D:\Data\file.bin"),
        Path::new(r"D:\Target")
    ));
    assert!(!same_volume_lexical(
        Path::new(r"C:\Contoso\a.txt"),
        Path::new(r"D:\Contoso\a.txt")
    ));
    assert!(same_volume_lexical(
        Path::new(r"\\ServerA\Share1\dir\a.txt"),
        Path::new(r"\\servera\share1\other")
    ));
    assert!(!same_volume_lexical(
        Path::new(r"\\ServerA\Share1\a.txt"),
        Path::new(r"\\ServerA\Share2\a.txt")
    ));
}

#[cfg(windows)]
#[test]
fn hdrop_hglobal_round_trips_chinese_and_spaced_paths() {
    use windows::Win32::Foundation::GlobalFree;

    let inputs = vec![
        PathBuf::from(r"C:\Contoso Projects\中文报告 2026.docx"),
        PathBuf::from(r"D:\测试目录\带 空格 的文件\readme.txt"),
        PathBuf::from(r"\\contoso-nas\share\项目归档\data.tar"),
    ];

    let hglobal = build_hdrop_hglobal(&inputs).expect("build HGLOBAL");
    let decoded = extract_hdrop_files_from_hglobal(hglobal);
    // SAFETY: Test owns `hglobal` and frees it once after decoding.
    let _ = unsafe { GlobalFree(Some(hglobal)) };

    assert_eq!(decoded, inputs);
}

#[cfg(windows)]
#[test]
fn com_data_object_round_trips_hdrop_and_enumerates_formatetc() {
    use windows::Win32::Foundation::{DV_E_FORMATETC, S_OK};
    use windows::Win32::System::Com::{DATADIR_GET, DVASPECT_CONTENT, FORMATETC, TYMED_HGLOBAL};
    use windows::Win32::System::Ole::CF_HDROP;

    let inputs = vec![
        PathBuf::from(r"C:\Contoso\第一份文档.pdf"),
        PathBuf::from(r"C:\Contoso\Sub Folder\with spaces.png"),
    ];
    let data_obj = data_object::create_file_drop_data_object(inputs.clone());

    let valid_fmt = FORMATETC {
        cfFormat: CF_HDROP.0,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
    };
    // SAFETY: Valid COM `IDataObject` and stack `FORMATETC`.
    assert_eq!(unsafe { data_obj.QueryGetData(&valid_fmt) }, S_OK);

    let invalid_fmt = FORMATETC {
        cfFormat: 1, // CF_TEXT
        ..valid_fmt
    };
    // SAFETY: Valid COM `IDataObject` and stack `FORMATETC`.
    let invalid_hr = unsafe { data_obj.QueryGetData(&invalid_fmt) };
    assert_eq!(invalid_hr, DV_E_FORMATETC);

    let extracted = hdrop::extract_hdrop_files_from_data_object(&data_obj).expect("extract hdrop");
    assert_eq!(extracted, inputs);

    // SAFETY: Valid COM `IDataObject`.
    let enumerator = unsafe { data_obj.EnumFormatEtc(DATADIR_GET.0 as u32) }
        .expect("EnumFormatEtc(DATADIR_GET)");
    let mut fetched_fmt = [FORMATETC::default()];
    let mut fetched = 0u32;
    // SAFETY: Valid `IEnumFORMATETC` and 1-element output slice.
    let hr = unsafe { enumerator.Next(&mut fetched_fmt, Some(&mut fetched)) };
    assert_eq!(hr, S_OK);
    assert_eq!(fetched, 1);
    assert_eq!(fetched_fmt[0].cfFormat, CF_HDROP.0);
}

#[cfg(windows)]
#[test]
fn com_drop_target_forwards_drag_lifecycle_and_guard_registers_cleanly() {
    use crossbeam_channel::unbounded;
    use windows::Win32::Foundation::{HWND, POINTL};
    use windows::Win32::System::Ole::{
        DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_MOVE, DROPEFFECT_NONE, IDropTarget,
    };
    use windows::Win32::System::SystemServices::{MK_CONTROL, MK_SHIFT, MODIFIERKEYS_FLAGS};
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, WS_EX_TOOLWINDOW, WS_POPUP,
    };
    use windows::core::w;

    let (tx, rx) = unbounded();
    let files = vec![PathBuf::from(r"D:\Contoso\测试文件.txt")];
    let target_path = PathBuf::from(r"D:\Target");
    let shared_layout = Arc::new(Mutex::new(DropTargetLayout {
        default_dir: Some(target_path.clone()),
        scale_factor: 1.0,
        zones: Vec::new(),
    }));
    let data_obj = data_object::create_file_drop_data_object(files.clone());

    let target: IDropTarget = ExplorerDropTarget {
        hwnd: windows::Win32::Foundation::HWND::default(),
        tx: tx.clone(),
        layout: Arc::clone(&shared_layout),
        drag_state: Mutex::new(ActiveDragState::default()),
    }
    .into();

    let all = DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK;
    let mut eff = all;
    // SAFETY: Valid COM `IDropTarget` and `IDataObject` on stack.
    unsafe {
        target.DragEnter(
            &data_obj,
            MODIFIERKEYS_FLAGS(0),
            POINTL { x: 10, y: 20 },
            &mut eff,
        )
    }
    .expect("DragEnter");
    // Non-rendering hover check does not call `GetData`, returning conservative `Copy`.
    assert_eq!(eff, DROPEFFECT_COPY);

    // Invalidating target_dir clears the drop effect and notifies listener; restoring recovers it.
    shared_layout.lock().unwrap().default_dir = None;
    let mut eff_none = all;
    // SAFETY: Valid COM `IDropTarget`.
    unsafe { target.DragOver(MK_CONTROL, POINTL { x: 12, y: 22 }, &mut eff_none) }
        .expect("DragOver invalid");
    assert_eq!(eff_none, DROPEFFECT_NONE);

    shared_layout.lock().unwrap().default_dir = Some(target_path.clone());
    let mut eff_over = all;
    // SAFETY: Valid COM `IDropTarget`.
    unsafe { target.DragOver(MK_CONTROL, POINTL { x: 15, y: 25 }, &mut eff_over) }
        .expect("DragOver recovered");
    assert_eq!(eff_over, DROPEFFECT_COPY);

    // Explicit Shift drop matches Shift hover -> emits `OleDropEffect::Move` with `target_dir`
    // snapshot, while returning `DROPEFFECT_NONE` to the COM caller (Optimized Move safety).
    let mut eff_drop = all;
    // SAFETY: Valid COM `IDropTarget` and `IDataObject`.
    unsafe { target.Drop(&data_obj, MK_SHIFT, POINTL { x: 30, y: 40 }, &mut eff_drop) }
        .expect("Drop");
    assert_eq!(eff_drop, DROPEFFECT_NONE);

    // Invalid target drop must still emit `DragLeave` so the UI clears any hover banner.
    shared_layout.lock().unwrap().default_dir = None;
    let mut eff_invalid_drop = all;
    // SAFETY: Valid COM `IDropTarget` and `IDataObject`.
    unsafe {
        target.Drop(
            &data_obj,
            MK_CONTROL,
            POINTL { x: 35, y: 45 },
            &mut eff_invalid_drop,
        )
    }
    .expect("Drop invalid target");
    assert_eq!(eff_invalid_drop, DROPEFFECT_NONE);

    // SAFETY: Valid COM `IDropTarget`.
    unsafe { target.DragLeave() }.expect("DragLeave");

    assert_eq!(
        rx.try_recv().ok(),
        Some(OleDropEvent::DragEnter {
            files: Vec::new(),
            effect: OleDropEffect::Copy,
            x: 10,
            y: 20,
        })
    );
    assert_eq!(
        rx.try_recv().ok(),
        Some(OleDropEvent::DragOver {
            effect: OleDropEffect::None,
            x: 12,
            y: 22,
        })
    );
    assert_eq!(
        rx.try_recv().ok(),
        Some(OleDropEvent::DragOver {
            effect: OleDropEffect::Copy,
            x: 15,
            y: 25,
        })
    );
    assert_eq!(
        rx.try_recv().ok(),
        Some(OleDropEvent::Drop {
            files,
            target_dir: target_path,
            effect: OleDropEffect::Move,
            x: 30,
            y: 40,
            async_op_id: None,
        })
    );
    assert_eq!(rx.try_recv().ok(), Some(OleDropEvent::DragLeave));
    assert_eq!(rx.try_recv().ok(), Some(OleDropEvent::DragLeave));

    // Verify real `OleInitialize` + `RegisterDragDrop` + `RevokeDragDrop` on a hidden window.
    let hwnd: HWND = unsafe {
        // SAFETY: Hidden temporary `"STATIC"` popup window owned and destroyed in this test.
        CreateWindowExW(
            WS_EX_TOOLWINDOW,
            w!("STATIC"),
            w!(""),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            None,
            None,
        )
    }
    .expect("create hidden test window");

    {
        let guard = OleDropTargetGuard::register(hwnd.0 as isize, tx).expect("register dnd");
        assert_eq!(guard.hwnd(), hwnd.0 as isize);
        guard.set_target_dir(Some(PathBuf::from(r"C:\Contoso")));
    }

    // SAFETY: Destroys temporary hidden test window after `OleDropTargetGuard` revoked DnD.
    let _ = unsafe { DestroyWindow(hwnd) };
}

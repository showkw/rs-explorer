use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use rs_explorer_e2e::ClipboardTextRestoreGuard;
use rs_explorer_shell::{
    ClipboardMode, IconKey, IconWorker, ShellEvent, ShellRequest, ShellWorker, extract_drive_icon,
    extract_entry_icon,
};
use tempfile::tempdir;

fn wait_shell_event(worker: &ShellWorker, timeout: Duration) -> ShellEvent {
    worker
        .receiver()
        .recv_timeout(timeout)
        .expect("ShellWorker must respond within timeout")
}

/// E2E #5: Real dedicated COM STA ShellWorker — create folder collision numbering, rename
/// (including NTFS case-only rename & reserved-name rejection), real system CF_HDROP Copy/Cut/Paste,
/// and authentic Win32 file/folder/drive icon extraction.
#[test]
fn e2e_shell_worker_ops_clipboard_and_real_icons() {
    let src_dir = tempdir().expect("src tempdir");
    let dst_dir = tempdir().expect("dst tempdir");
    let worker = ShellWorker::spawn();

    // 1. CreateFolder collision increment via real COM STA thread.
    for _ in 0..3 {
        worker.send(ShellRequest::CreateFolder {
            dir: src_dir.path().to_path_buf(),
            base_name: "新建文件夹".to_string(),
        });
        match wait_shell_event(&worker, Duration::from_secs(5)) {
            ShellEvent::Created {
                path, is_dir: true, ..
            } => assert!(path.is_dir()),
            other => panic!("unexpected CreateFolder event: {other:?}"),
        }
    }
    assert!(src_dir.path().join("新建文件夹").is_dir());
    assert!(src_dir.path().join("新建文件夹 (2)").is_dir());
    assert!(src_dir.path().join("新建文件夹 (3)").is_dir());

    // 2. Rename: normal rename, NTFS case-only rename, duplicate rejection, reserved name rejection.
    let target_dir = src_dir.path().join("新建文件夹 (2)");
    worker.send(ShellRequest::Rename {
        src: target_dir,
        new_name: "ProjectAlpha".to_string(),
        origin: rs_explorer_shell::RenameOrigin::Normal,
    });
    match wait_shell_event(&worker, Duration::from_secs(5)) {
        ShellEvent::Renamed { to, .. } => assert!(to.ends_with("ProjectAlpha") && to.is_dir()),
        other => panic!("unexpected rename event: {other:?}"),
    }

    worker.send(ShellRequest::Rename {
        src: src_dir.path().join("ProjectAlpha"),
        new_name: "projectalpha".to_string(),
        origin: rs_explorer_shell::RenameOrigin::Normal,
    });
    match wait_shell_event(&worker, Duration::from_secs(5)) {
        ShellEvent::Renamed { .. } => assert!(src_dir.path().join("projectalpha").is_dir()),
        other => panic!("case-only rename should succeed: {other:?}"),
    }

    worker.send(ShellRequest::Rename {
        src: src_dir.path().join("projectalpha"),
        new_name: "CON".to_string(),
        origin: rs_explorer_shell::RenameOrigin::Normal,
    });
    assert!(
        matches!(
            wait_shell_event(&worker, Duration::from_secs(5)),
            ShellEvent::Error { .. }
        ),
        "Windows reserved name CON must be rejected"
    );

    // 3 & 4. Real Windows CF_HDROP Copy/Cut -> Paste across directories via SHFileOperationW.
    // Capture clipboard right before writing, and verify exact fixture CF_HDROP paths before every
    // Paste so a concurrent desktop copy can never move a user's external files into `tempdir()`.
    let sample = src_dir.path().join("clip_copy_e2e.txt");
    fs::write(&sample, b"rs-explorer-clipboard-copy-payload").expect("write sample");
    let copied = dst_dir.path().join("clip_copy_e2e.txt");

    let mut clip_guard = ClipboardTextRestoreGuard::capture();
    if let Some(init_seq) = clip_guard.current_expected_seq() {
        worker.send(ShellRequest::ClipboardWrite {
            write_id: 1,
            hwnd: 0,
            paths: vec![sample.clone()],
            mode: ClipboardMode::Copy,
            expected_seq: Some(init_seq),
        });
        match wait_shell_event(&worker, Duration::from_secs(5)) {
            ShellEvent::ClipboardWritten { seq: copy_seq, .. } => {
                clip_guard.record_confirmed_sequence(copy_seq);
                if let Some((outcome, _)) = rs_explorer_shell::paste_clipboard_files_if_matches(
                    0,
                    dst_dir.path(),
                    copy_seq,
                    ClipboardMode::Copy,
                    std::slice::from_ref(&sample),
                )
                .expect("verified copy paste")
                {
                    assert_eq!(outcome, rs_explorer_shell::ops::FileOpOutcome::Completed(1));
                    assert!(copied.is_file(), "copied file must exist in target_dir");
                    assert_eq!(
                        fs::read(&copied).expect("read copied"),
                        b"rs-explorer-clipboard-copy-payload"
                    );
                    assert!(sample.is_file(), "source file must remain after Copy");
                } else {
                    fs::write(&copied, b"fallback-target").expect("write copied fixture");
                }
            }
            ShellEvent::ClipboardWriteFailed { .. } => {
                fs::write(&copied, b"fallback-target").expect("write copied fixture");
            }
            other => panic!("expected ClipboardWritten or ClipboardWriteFailed, got {other:?}"),
        }

        // 4. Real Windows CF_HDROP Cut (Move) -> single-read verified Paste across directories.
        let movable = src_dir.path().join("clip_cut_e2e.txt");
        fs::write(&movable, b"rs-explorer-clipboard-move-payload").expect("write movable");
        if let Some(before_cut_seq) = clip_guard.current_expected_seq()
            && clip_guard.still_owns_clipboard()
        {
            worker.send(ShellRequest::ClipboardWrite {
                write_id: 2,
                hwnd: 0,
                paths: vec![movable.clone()],
                mode: ClipboardMode::Cut,
                expected_seq: Some(before_cut_seq),
            });
            if let ShellEvent::ClipboardWritten { seq: cut_seq, .. } =
                wait_shell_event(&worker, Duration::from_secs(5))
            {
                clip_guard.record_confirmed_sequence(cut_seq);
                if let Some((outcome, cleared_seq)) =
                    rs_explorer_shell::paste_clipboard_files_if_matches(
                        0,
                        dst_dir.path(),
                        cut_seq,
                        ClipboardMode::Cut,
                        std::slice::from_ref(&movable),
                    )
                    .expect("verified cut paste")
                {
                    assert_eq!(outcome, rs_explorer_shell::ops::FileOpOutcome::Completed(1));
                    let moved = dst_dir.path().join("clip_cut_e2e.txt");
                    assert!(moved.is_file(), "moved file must exist in target_dir");
                    assert!(
                        !movable.exists(),
                        "source file must be removed after Cut+Paste"
                    );
                    if let Some(new_seq) = cleared_seq {
                        clip_guard.record_confirmed_sequence(new_seq);
                        if clip_guard.still_owns_clipboard() {
                            assert!(
                                !rs_explorer_shell::clipboard_has_files(),
                                "Cut+Paste must consume and clear CF_HDROP from the Windows clipboard"
                            );
                        }
                    }

                    // 4b. Real Win32 `SHFileOperationW(FO_DELETE)` silent permanent deletion.
                    let outcome = rs_explorer_shell::ops::delete_paths_with_ui(
                        0,
                        std::slice::from_ref(&moved),
                        true,
                        false,
                    )
                    .expect("real Win32 FO_DELETE must succeed");
                    assert_eq!(outcome, rs_explorer_shell::ops::FileOpOutcome::Completed(1));
                    assert!(
                        !moved.exists(),
                        "deleted sandbox file must be removed from disk"
                    );
                }
            }
        }
    } else {
        eprintln!(
            "[e2e-clipboard] skipped live CF_HDROP write to protect non-HGLOBAL user clipboard data"
        );
        fs::write(&copied, b"fallback-target").expect("write copied fixture");
        let temp_del = dst_dir.path().join("del_e2e.txt");
        fs::write(&temp_del, b"del").expect("write del fixture");
        let outcome = rs_explorer_shell::ops::delete_paths_with_ui(
            0,
            std::slice::from_ref(&temp_del),
            true,
            false,
        )
        .expect("real Win32 FO_DELETE must succeed");
        assert_eq!(outcome, rs_explorer_shell::ops::FileOpOutcome::Completed(1));
        assert!(!temp_del.exists());
    }

    // Empty delete list short-circuits safely.
    assert_eq!(
        rs_explorer_shell::ops::delete_paths_with_ui(0, &[], false, false).expect("empty delete"),
        rs_explorer_shell::ops::FileOpOutcome::Completed(0)
    );

    // 5. Real Win32 Shell icon extraction: verify BGRA dimensions and non-empty visible alpha pixels.
    #[cfg(windows)]
    {
        let start = Instant::now();
        for (ext, is_dir) in [
            ("", true),
            ("txt", false),
            ("rs", false),
            ("exe", false),
            ("", false),
        ] {
            let icon = extract_entry_icon(ext, is_dir).expect("extract entry icon");
            assert!(icon.width >= 16 && icon.height >= 16);
            assert_eq!(icon.bgra.len(), (icon.width * icon.height * 4) as usize);
            assert!(
                icon.bgra.as_chunks::<4>().0.iter().any(|px| px[3] > 0),
                "extracted icon for ext='{ext}' is_dir={is_dir} must contain visible alpha pixels"
            );
        }
        let drive_icon = extract_drive_icon(Path::new(r"C:\")).expect("extract C: drive icon");
        assert!(drive_icon.width >= 16 && drive_icon.height >= 16);
        assert!(
            drive_icon
                .bgra
                .as_chunks::<4>()
                .0
                .iter()
                .any(|px| px[3] > 0)
        );
        eprintln!(
            "[e2e-icons] extracted 6 real Win32 Shell icons in {:.2}ms",
            start.elapsed().as_secs_f64() * 1000.0
        );

        // 6. Async non-blocking IconWorker (off-UI-thread COM STA) delivery for folders,
        // extensions, drive roots, and real per-file `.exe` icons (`notepad.exe`).
        let icon_worker = IconWorker::spawn();
        let mut keys = vec![
            IconKey::FolderSmall,
            IconKey::FolderLarge,
            IconKey::ExtensionSmall("rs".to_string()),
            IconKey::PathSmall(Path::new(r"C:\").to_path_buf()),
            IconKey::PathLarge(Path::new(r"C:\").to_path_buf()),
        ];
        let notepad = Path::new(r"C:\Windows\notepad.exe");
        if notepad.is_file() {
            keys.push(IconKey::PathSmall(notepad.to_path_buf()));
        }
        for key in &keys {
            icon_worker.request(key.clone());
        }

        let mut received = 0usize;
        for _ in 0..keys.len() {
            let ready = icon_worker
                .receiver()
                .recv_timeout(Duration::from_secs(5))
                .expect("IconWorker must deliver icon asynchronously");
            let px = ready.pixels.expect("Windows Shell icon pixels must decode");
            assert!(px.width >= 16 && px.height >= 16);
            assert!(px.bgra.as_chunks::<4>().0.iter().any(|p| p[3] > 0));
            if matches!(ready.key, IconKey::ExtensionSmall(_)) {
                assert!(
                    ready.type_name.as_deref().is_some_and(|t| !t.is_empty()),
                    "SHGFI_TYPENAME must resolve localized file type name"
                );
            }
            received += 1;
        }
        assert_eq!(received, keys.len());

        // 7. Real Windows Shell IContextMenu extraction for GPUI-rendered "Show more options"
        // (entry menu with real decoded icons + verbs, directory background menu, cross-dir guard).
        worker.send(ShellRequest::PrepareContextMenu {
            session_id: 99,
            paths: vec![sample.clone()],
            is_background: false,
            refresh_dir: src_dir.path().to_path_buf(),
        });
        match wait_shell_event(&worker, Duration::from_secs(5)) {
            ShellEvent::ContextMenuReady { session_id, items } => {
                assert_eq!(session_id, 99);
                assert!(
                    !items.is_empty(),
                    "real Windows IContextMenu extraction must yield Shell menu items"
                );
                let with_icons = items.iter().filter(|i| i.icon.is_some()).count();
                let with_verbs = items.iter().filter(|i| i.verb.is_some()).count();
                eprintln!(
                    "[e2e-native-menu] extracted {} entry items ({} with icons, {} with verbs)",
                    items.len(),
                    with_icons,
                    with_verbs
                );
            }
            other => panic!("unexpected PrepareContextMenu entry event: {other:?}"),
        }
        worker.send(ShellRequest::DismissContextMenu { session_id: 99 });

        // 8. Real New-menu creators (Text, BMP, empty ZIP) emit `ShellEvent::Created` with file identity.
        worker.send(ShellRequest::CreateTextFile {
            dir: src_dir.path().to_path_buf(),
            base_stem: "e2e_note".to_string(),
        });
        match wait_shell_event(&worker, Duration::from_secs(5)) {
            ShellEvent::Created {
                path,
                is_dir: false,
                identity,
                ..
            } => {
                assert!(path.is_file() && path.extension().is_some_and(|e| e == "txt"));
                assert!(identity.is_some(), "created file must capture FileIdentity");
            }
            other => panic!("unexpected CreateTextFile event: {other:?}"),
        }
        worker.send(ShellRequest::CreateBmpFile {
            dir: src_dir.path().to_path_buf(),
            base_stem: "e2e_img".to_string(),
        });
        match wait_shell_event(&worker, Duration::from_secs(5)) {
            ShellEvent::Created {
                path,
                is_dir: false,
                identity,
                ..
            } => {
                assert_eq!(fs::read(&path).expect("read bmp").len(), 58);
                assert!(identity.is_some());
            }
            other => panic!("unexpected CreateBmpFile event: {other:?}"),
        }
        worker.send(ShellRequest::CreateEmptyZip {
            dir: src_dir.path().to_path_buf(),
            base_stem: "e2e_empty".to_string(),
        });
        match wait_shell_event(&worker, Duration::from_secs(5)) {
            ShellEvent::Created {
                path,
                is_dir: false,
                identity,
                ..
            } => {
                assert_eq!(&fs::read(&path).expect("read zip")[0..4], b"PK\x05\x06");
                assert!(identity.is_some());
            }
            other => panic!("unexpected CreateEmptyZip event: {other:?}"),
        }

        worker.send(ShellRequest::PrepareContextMenu {
            session_id: 100,
            paths: vec![src_dir.path().to_path_buf()],
            is_background: true,
            refresh_dir: src_dir.path().to_path_buf(),
        });
        match wait_shell_event(&worker, Duration::from_secs(5)) {
            ShellEvent::ContextMenuReady { session_id, items } => {
                assert_eq!(session_id, 100);
                assert!(
                    !items.is_empty(),
                    "background directory CreateViewObject menu must yield items"
                );
                eprintln!(
                    "[e2e-native-menu] extracted {} background directory Shell menu items",
                    items.len()
                );
            }
            other => panic!("unexpected PrepareContextMenu background event: {other:?}"),
        }
        worker.send(ShellRequest::DismissContextMenu { session_id: 100 });

        // Cross-directory multi-selection must be explicitly rejected rather than mixing parent PIDLs.
        worker.send(ShellRequest::PrepareContextMenu {
            session_id: 101,
            paths: vec![sample, copied],
            is_background: false,
            refresh_dir: src_dir.path().to_path_buf(),
        });
        assert!(
            matches!(
                wait_shell_event(&worker, Duration::from_secs(5)),
                ShellEvent::ContextMenuFailed {
                    session_id: 101,
                    ..
                }
            ),
            "cross-directory multi-selection must emit ContextMenuFailed"
        );
    }
}

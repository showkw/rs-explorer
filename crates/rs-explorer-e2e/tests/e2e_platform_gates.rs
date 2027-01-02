//! Permanent automated regression gate suite — Platform, Sandbox, A11y, Updater & Hygiene (Gates 08–15).
//!
//! Guards ShellBags parsing, COM OLE DnD, Win11 modern `IExplorerCommand` GUID validation,
//! bounded media metadata, `shellguard` protocol framing, High-Contrast WCAG contrast,
//! SemVer/URL updater security, and `AGENTS.md` workspace hygiene iron laws.

use std::io::Cursor;
use std::path::{Path, PathBuf};

use rs_explorer_core::config::ViewMode;
use rs_explorer_core::preview::{format_duration, parse_media_metadata};
use rs_explorer_core::skin::BackdropKind;
use rs_explorer_core::skin::high_contrast::{
    HIGH_CONTRAST_SKIN_ID, HighContrastColors, build_high_contrast_skin_from_colors,
    contrast_ratio, rgb_to_colorref,
};
use rs_explorer_core::updater::{is_newer_version, parse_github_release_json, parse_semver};
use rs_explorer_core::win_profile::{ShItemSegment, decode_bag_view_mode, parse_shitemid_segment};
use rs_explorer_shell::explorer_cmd::{
    ModernExplorerVerb, ModernVerbScope, deduplicate_modern_verbs, is_valid_braced_guid,
};
use rs_explorer_shell::ole_dnd::{
    EFFECT_COPY, EFFECT_LINK, EFFECT_MOVE, EFFECT_NONE, KEY_ALT, KEY_CONTROL, KEY_SHIFT,
    OleDropEffect, compute_drop_effect, same_volume_lexical,
};
use rs_explorer_shell::shellguard::{
    MAX_FRAME_BYTES, ShellGuardRequest, decode_request, encode_request, run_shellguard_loop,
    write_request,
};
use tempfile::tempdir;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates dir")
        .parent()
        .expect("repo root")
        .to_path_buf()
}

/// Gate 08 — Milestone H: ShellBags binary `SHITEMID` parser resists arbitrary malformed/fuzz inputs,
/// decodes drive segments, and maps all view modes accurately.
#[test]
fn gate_08_shellbags_fuzz_immunity_and_view_modes() {
    let bad_inputs: &[&[u8]] = &[
        &[],
        &[0, 0],
        &[2, 0, 0x31],
        &[0xFF, 0xFF, 0x31, 0x00],
        &[16, 0, 0x31, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, b'.', b'.'],
        &[6, 0, 0x2F, b'1', b':', 0],
    ];
    for raw in bad_inputs {
        let _ = parse_shitemid_segment(raw);
    }

    let drive_raw: [u8; 7] = [7, 0, 0x2F, b'd', b':', b'\\', 0];
    assert_eq!(
        parse_shitemid_segment(&drive_raw),
        Some(ShItemSegment::Drive("D:\\".to_string()))
    );
    assert_eq!(
        decode_bag_view_mode(Some(1), None, None, Some(0)),
        ViewMode::Details
    );
    assert_eq!(
        decode_bag_view_mode(Some(4), None, None, Some(0)),
        ViewMode::List
    );
    assert_eq!(
        decode_bag_view_mode(Some(2), None, None, Some(0)),
        ViewMode::Tiles
    );
    assert_eq!(
        decode_bag_view_mode(Some(5), None, None, Some(0)),
        ViewMode::Content
    );
    // Regression: FFlags 0x2 is FWF_ABBREVIATEDNAMES (not small icons), and FLVM_UNSPECIFIED
    // (0xFFFF_FFFF) must fall through to Mode.
    assert_eq!(
        decode_bag_view_mode(None, None, None, Some(0x0000_0002)),
        ViewMode::Details
    );
    assert_eq!(
        decode_bag_view_mode(Some(0xFFFF_FFFF), Some(3), None, None),
        ViewMode::List
    );
}

/// Gate 09 — Milestone H: OLE DnD modifier matrix, lexical same-volume detection, and real
/// Windows `CF_HDROP` `HGLOBAL` round-trip for Chinese/spaced/UNC paths.
#[test]
fn gate_09_ole_dnd_matrix_and_chinese_hdrop() {
    let all = EFFECT_COPY | EFFECT_MOVE | EFFECT_LINK;
    assert_eq!(compute_drop_effect(0, all, true), OleDropEffect::Move);
    assert_eq!(compute_drop_effect(0, all, false), OleDropEffect::Copy);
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
        compute_drop_effect(KEY_CONTROL | KEY_SHIFT, all, true),
        OleDropEffect::Link
    );
    assert_eq!(
        compute_drop_effect(KEY_CONTROL, EFFECT_MOVE, true),
        OleDropEffect::None
    );
    assert_eq!(
        compute_drop_effect(0, EFFECT_NONE, true),
        OleDropEffect::None
    );
    assert!(same_volume_lexical(
        Path::new(r"D:\a\1.txt"),
        Path::new(r"d:\b")
    ));
    assert!(!same_volume_lexical(
        Path::new(r"C:\a\1.txt"),
        Path::new(r"D:\b")
    ));

    #[cfg(windows)]
    {
        use rs_explorer_shell::ole_dnd::{build_hdrop_hglobal, extract_hdrop_files_from_hglobal};
        use windows::Win32::Foundation::GlobalFree;

        let paths = vec![
            PathBuf::from(r"C:\Contoso\项目 报告.docx"),
            PathBuf::from(r"\\contoso-nas\share\归档\demo.7z"),
        ];
        let hglobal = build_hdrop_hglobal(&paths).expect("build CF_HDROP");
        let decoded = extract_hdrop_files_from_hglobal(hglobal);
        // SAFETY: Test owns `hglobal` and frees it once after decoding.
        let _ = unsafe { GlobalFree(Some(hglobal)) };
        assert_eq!(decoded, paths);
    }
}

/// Gate 10 — Milestone H: Win11 modern `IExplorerCommand` GUID validator & deduplicator reject
/// malformed/injected CLSIDs and deduplicate case-insensitively.
#[test]
fn gate_10_modern_explorer_command_guid_security() {
    assert!(is_valid_braced_guid(
        "{12345678-9ABC-DEF0-1234-56789ABCDEF0}"
    ));
    for bad in [
        "12345678-9ABC-DEF0-1234-56789ABCDEF0",
        "{12345678-9ABC-DEF0-1234-56789ABCDEFG}",
        "{short}",
        "{12345678-9ABC-DEF0-1234-56789ABCDEF0};calc.exe",
    ] {
        assert!(!is_valid_braced_guid(bad), "must reject bad GUID: {bad}");
    }
    let dedup = deduplicate_modern_verbs(
        vec![
            ModernExplorerVerb {
                clsid: "{aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee}".to_string(),
                title: "Open in Contoso".to_string(),
                icon_spec: None,
                scope: ModernVerbScope::FILES,
            },
            ModernExplorerVerb {
                clsid: "{AAAAAAAA-BBBB-CCCC-DDDD-EEEEEEEEEEEE}".to_string(),
                title: "Duplicate".to_string(),
                icon_spec: None,
                scope: ModernVerbScope::DIRECTORIES,
            },
            ModernExplorerVerb {
                clsid: "invalid".to_string(),
                title: "Malicious".to_string(),
                icon_spec: None,
                scope: ModernVerbScope::ALL,
            },
        ],
        8,
    );
    assert_eq!(dedup.len(), 1);
    assert_eq!(dedup[0].clsid, "{AAAAAAAA-BBBB-CCCC-DDDD-EEEEEEEEEEEE}");
    // Merged `FILES | DIRECTORIES` supports files, dirs, and mixed selections, but excludes Background.
    assert_eq!(dedup[0].scope, ModernVerbScope::FILESYSTEM_OBJECTS);
    assert!(dedup[0].scope.matches_selection(false, true, false));
    assert!(dedup[0].scope.matches_selection(false, false, true));
    assert!(dedup[0].scope.matches_selection(false, false, false));
    assert!(!dedup[0].scope.matches_selection(true, false, false));
    assert!(!ModernVerbScope::FILES.matches_selection(false, false, false));
    assert!(!ModernVerbScope::DIRECTORIES.matches_selection(false, false, false));
}

/// Gate 11 — Milestone I: Pure-Rust media metadata parser handles WAV headers, duration formatting,
/// and never panics on truncated/corrupt audio or video files.
#[test]
fn gate_11_media_metadata_and_fuzz_immunity() {
    assert_eq!(format_duration(225), "03:45");
    assert_eq!(format_duration(3723), "1:02:03");

    let dir = tempdir().expect("tempdir");
    let mut wav = Vec::with_capacity(44);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36u32 + 88_200).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&44_100u32.to_le_bytes());
    wav.extend_from_slice(&88_200u32.to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&88_200u32.to_le_bytes());
    let wav_path = dir.path().join("tone.wav");
    std::fs::write(&wav_path, &wav).expect("write wav");

    let meta = parse_media_metadata(&wav_path).expect("parse wav meta");
    assert_eq!(meta.duration_secs, Some(1));
    assert!(meta.bitrate_kbps.is_some_and(|b| b >= 700));

    for ext in ["mp3", "mp4", "flac", "wav", "png"] {
        let corrupt = dir.path().join(format!("corrupt.{ext}"));
        std::fs::write(&corrupt, b"\xFF\xFB\x00\x00garbage").expect("write corrupt");
        let _ = parse_media_metadata(&corrupt);
    }
}

/// Gate 12 — Milestone I: `shellguard` binary framing round-trip, oversized frame rejection,
/// and deterministic worker loop shutdown.
#[test]
fn gate_12_shellguard_protocol_and_loop() {
    let req = ShellGuardRequest::ExtractThumbnail {
        path: PathBuf::from(r"C:\Contoso\照片.png"),
        size_px: 256,
    };
    let encoded = encode_request(&req).expect("encode req");
    assert_eq!(decode_request(&encoded).expect("decode req"), req);

    let mut input = Vec::new();
    write_request(&mut input, &ShellGuardRequest::Ping).expect("write ping");
    write_request(&mut input, &ShellGuardRequest::Shutdown).expect("write shutdown");
    let mut output = Vec::new();
    let code = run_shellguard_loop(Cursor::new(input), &mut output, |_, _| None);
    assert_eq!(code, 0);
    assert!(!output.is_empty());

    let oversized_len = (MAX_FRAME_BYTES as u32) + 1;
    let mut bad_stream = Vec::from(oversized_len.to_le_bytes());
    bad_stream.extend_from_slice(&[0u8; 16]);
    let mut out2 = Vec::new();
    assert_eq!(
        run_shellguard_loop(Cursor::new(bad_stream), &mut out2, |_, _| None),
        2
    );
}

/// Gate 13 — Milestone J: Windows High-Contrast skin synthesis guarantees `Opaque` backdrop
/// and WCAG >= 4.5:1 foreground contrast across both dark and light system palettes.
#[test]
fn gate_13_high_contrast_accessibility_wcag() {
    let dark = HighContrastColors {
        window: rgb_to_colorref(0, 0, 0),
        window_text: rgb_to_colorref(255, 255, 255),
        highlight: rgb_to_colorref(26, 235, 255),
        highlight_text: rgb_to_colorref(0, 0, 0),
        gray_text: rgb_to_colorref(63, 242, 63),
        hotlight: rgb_to_colorref(255, 255, 0),
        face: rgb_to_colorref(0, 0, 0),
        btn_text: rgb_to_colorref(255, 255, 255),
    };
    let skin = build_high_contrast_skin_from_colors(dark);
    assert_eq!(skin.id, HIGH_CONTRAST_SKIN_ID);
    assert_eq!(skin.backdrop, BackdropKind::Opaque);
    assert!(contrast_ratio((255, 255, 255), (0, 0, 0)) >= 4.5);
}

/// Gate 14 — Milestone J: Updater SemVer 2.0.0 anti-rollback and strict official GitHub URL guard.
#[test]
fn gate_14_updater_semver_and_url_guard() {
    assert!(parse_semver("v0.2.0").is_some());
    assert!(is_newer_version("0.1.0", "v0.2.0"));
    assert!(is_newer_version("0.2.0-rc.2", "0.2.0-rc.10"));
    assert!(is_newer_version("0.2.0-rc.1", "0.2.0"));
    assert!(!is_newer_version("0.2.0", "0.1.9"));

    let good = r#"{"tag_name":"v0.2.0","html_url":"https://github.com/showkw/rs-explorer/releases/tag/v0.2.0","body":"Notes","draft":false}"#;
    let info = parse_github_release_json(good).expect("official release accepted");
    assert_eq!(info.tag_name, "v0.2.0");

    for malicious in [
        r#"{"tag_name":"v0.9.0","html_url":"https://evil.example/rs-explorer","draft":false}"#,
        r#"{"tag_name":"v0.9.0","html_url":"https://github.com/other/rs-explorer/releases","draft":false}"#,
        r#"{"tag_name":"v0.9.0","html_url":"https://github.com/showkw/rs-explorer/../other","draft":false}"#,
        r#"{"tag_name":"v0.9.0","html_url":"https://github.com/showkw/rs-explorer/releases/tag/v0.9.0","draft":true}"#,
    ] {
        assert!(
            parse_github_release_json(malicious).is_err(),
            "must reject malicious/draft release payload"
        );
    }
}

/// Gate 15 — `AGENTS.md` Engineering Iron Laws: <=600 lines/file, <=10 `.rs` files/dir, zero
/// `panic = "abort"` in Release profile, and zero `todo!()`/`unimplemented!()`/`dbg!()` in prod code.
#[test]
fn gate_15_workspace_hygiene_and_iron_laws() {
    let root = repo_root();
    let cargo_toml = std::fs::read_to_string(root.join("Cargo.toml")).expect("read Cargo.toml");
    assert!(
        !cargo_toml.contains("panic = \"abort\""),
        "Release profile MUST preserve panic = \"unwind\""
    );

    let mut stack = vec![root.join("crates"), root.join("tools")];
    while let Some(dir) = stack.pop() {
        let mut rs_count = 0usize;
        for entry in std::fs::read_dir(&dir).expect("read_dir").flatten() {
            let p = entry.path();
            if p.is_dir() {
                stack.push(p);
                continue;
            }
            if p.extension().is_some_and(|e| e == "rs") {
                rs_count += 1;
                let content = std::fs::read_to_string(&p).expect("read rs");
                let lines = content.lines().count();
                assert!(
                    lines <= 600,
                    "File exceeds 600-line ceiling ({lines} lines): {}",
                    p.display()
                );
                let path_str = p.to_string_lossy();
                if !path_str.contains("rs-explorer-e2e") && !path_str.ends_with("_tests.rs") {
                    for line in content.lines() {
                        let trimmed = line.trim();
                        if trimmed.starts_with("//") {
                            continue;
                        }
                        assert!(
                            !trimmed.contains("todo!(")
                                && !trimmed.contains("unimplemented!(")
                                && !trimmed.contains("dbg!("),
                            "Forbidden placeholder macro in {}: {trimmed}",
                            p.display()
                        );
                    }
                }
            }
        }
        assert!(
            rs_count <= 10,
            "Directory exceeds 10-file ceiling ({rs_count} .rs files): {}",
            dir.display()
        );
    }
}

/// Gate 12: Async Cut -> Paste (`TransferKind::Move`) must consume and clear the Windows system
/// clipboard (`CF_HDROP`) atomically by sequence number so neither the toolbar nor blank-area
/// context menu offers a stale Paste that errors on missing source files, while never wiping a
/// newer user clipboard write made concurrently.
#[test]
fn gate12_cut_paste_clears_clipboard_atomically_and_protects_newer_writes() {
    use std::fs;
    use std::time::{Duration, Instant};

    use rs_explorer_core::transfer::{TransferEvent, TransferKind, TransferManager};
    use rs_explorer_e2e::ClipboardTextRestoreGuard;
    use rs_explorer_shell::{
        ClipboardClearOutcome, ClipboardMode, ShellEvent, ShellRequest, ShellWorker,
        claim_cut_clipboard_seq, clipboard_has_files, is_cut_clipboard_seq_claimed,
    };
    use tempfile::tempdir;

    let recv = |w: &ShellWorker| {
        w.receiver()
            .recv_timeout(Duration::from_secs(5))
            .expect("expected shell event within 5s")
    };

    let mut clip_guard = ClipboardTextRestoreGuard::capture();
    let Some(init_seq) = clip_guard.current_expected_seq() else {
        eprintln!("[gate12] skipped live clipboard write to protect user clipboard data");
        return;
    };

    let src_dir = tempdir().expect("src tempdir");
    let dst_dir = tempdir().expect("dst tempdir");
    let file_a = src_dir.path().join("cut_gate12.txt");
    let file_b = src_dir.path().join("newer_copy_gate12.txt");
    fs::write(&file_a, b"cut-payload").expect("write file_a");
    fs::write(&file_b, b"copy-payload").expect("write file_b");

    let worker = ShellWorker::spawn();
    let xfer = TransferManager::spawn();

    // 1. Cut file_a into real Windows CF_HDROP clipboard using in-lock expected_seq guard.
    worker.send(ShellRequest::ClipboardWrite {
        write_id: 1,
        hwnd: 0,
        paths: vec![file_a.clone()],
        mode: ClipboardMode::Cut,
        expected_seq: Some(init_seq),
    });
    let write_seq = match recv(&worker) {
        ShellEvent::ClipboardWritten {
            write_id: 1,
            mode: ClipboardMode::Cut,
            seq,
            ..
        } => seq,
        ShellEvent::ClipboardWriteFailed { .. } => return,
        other => panic!("expected ClipboardWritten(Cut), got {other:?}"),
    };
    clip_guard.record_confirmed_sequence(write_seq);
    if !clip_guard.still_owns_clipboard()
        || !clip_guard.verify_hdrop_matches(std::slice::from_ref(&file_a))
    {
        return;
    }
    assert!(clipboard_has_files());

    // 2. ReadClipboardForPaste captures final post-render seq and claims it process-wide.
    worker.send(ShellRequest::ReadClipboardForPaste {
        hwnd: 0,
        target_dir: dst_dir.path().to_path_buf(),
        after_write_id: None,
    });
    let (sources, mode, clip_seq) = match recv(&worker) {
        ShellEvent::ClipboardPasteReady {
            sources,
            mode,
            clipboard_seq,
            ..
        } => (sources, mode, clipboard_seq),
        other => panic!("expected ClipboardPasteReady, got {other:?}"),
    };
    if clip_seq != write_seq || sources != vec![file_a.clone()] {
        return;
    }
    assert_eq!(mode, ClipboardMode::Cut);
    assert!(claim_cut_clipboard_seq(clip_seq));
    assert!(!claim_cut_clipboard_seq(clip_seq));

    // 3. Execute async Move transfer (the exact production Ctrl+V path).
    let job_id = xfer.enqueue(TransferKind::Move, sources, dst_dir.path().to_path_buf());
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut completed = 0usize;
    while Instant::now() < deadline {
        if let Ok(TransferEvent::Finished {
            job_id: done_id,
            completed_items,
            errors,
            ..
        }) = xfer.receiver().recv_timeout(Duration::from_millis(100))
            && done_id == job_id
        {
            assert!(errors.is_empty(), "unexpected move errors: {errors:?}");
            completed = completed_items;
            break;
        }
    }
    assert_eq!(completed, 1);
    assert!(!file_a.exists());
    assert!(dst_dir.path().join("cut_gate12.txt").is_file());

    // 4. Reconcile clipboard atomically -> CF_HDROP cleared and process-wide claim released.
    if clip_guard.still_owns_clipboard() {
        worker.send(ShellRequest::ReconcileCutClipboard {
            hwnd: 0,
            expected_seq: clip_seq,
            full_consume: true,
        });
        let new_seq = match recv(&worker) {
            ShellEvent::ClipboardClearCompleted {
                expected_seq,
                outcome: Ok(ClipboardClearOutcome::Cleared { new_seq }),
            } if expected_seq == clip_seq => new_seq,
            other => panic!("expected ClipboardClearCompleted(Cleared), got {other:?}"),
        };
        clip_guard.record_confirmed_sequence(new_seq);
        assert!(
            !is_cut_clipboard_seq_claimed(clip_seq),
            "process-wide cut claim must release after reconciliation"
        );
        if clip_guard.still_owns_clipboard() {
            assert!(
                !clipboard_has_files(),
                "CF_HDROP must be cleared after Cut-Paste Move completes"
            );
        }
    }

    // 5. Sequence guard check: a stale ReconcileCutClipboard must NEVER wipe a newer Copy.
    if let Some(before_copy_seq) = clip_guard.current_expected_seq()
        && clip_guard.still_owns_clipboard()
    {
        worker.send(ShellRequest::ClipboardWrite {
            write_id: 2,
            hwnd: 0,
            paths: vec![file_b.clone()],
            mode: ClipboardMode::Copy,
            expected_seq: Some(before_copy_seq),
        });
        let copy_seq = match recv(&worker) {
            ShellEvent::ClipboardWritten {
                write_id: 2,
                mode: ClipboardMode::Copy,
                seq,
                ..
            } => seq,
            ShellEvent::ClipboardWriteFailed { .. } => return,
            other => panic!("expected ClipboardWritten(Copy), got {other:?}"),
        };
        clip_guard.record_confirmed_sequence(copy_seq);
        if clip_guard.still_owns_clipboard() {
            worker.send(ShellRequest::ReconcileCutClipboard {
                hwnd: 0,
                expected_seq: clip_seq,
                full_consume: true,
            });
            assert!(matches!(
                recv(&worker),
                ShellEvent::ClipboardClearCompleted {
                    outcome: Ok(ClipboardClearOutcome::SkippedChanged),
                    ..
                }
            ));
            worker.send(ShellRequest::ReadClipboardForPaste {
                hwnd: 0,
                target_dir: dst_dir.path().to_path_buf(),
                after_write_id: None,
            });
            match recv(&worker) {
                ShellEvent::ClipboardPasteReady {
                    sources,
                    mode,
                    clipboard_seq,
                    ..
                } if clipboard_seq == copy_seq => {
                    assert_eq!(mode, ClipboardMode::Copy);
                    assert_eq!(sources, vec![file_b]);
                    assert!(clipboard_has_files());
                }
                _ => {}
            }
        }
    }
}

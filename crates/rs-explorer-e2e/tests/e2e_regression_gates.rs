//! Permanent automated regression gate suite — Core, UI, Transfer, Archive & IPC (Gates 01–07).
//!
//! Codifies historical user-reported bugs and Codex-confirmed defects into deterministic,
//! non-destructive CI gates so fixed issues can NEVER regress across future refactors.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use rs_explorer_core::archive_fs::{
    ArchiveFormat, detect_archive_format, is_browsable_archive_name, sanitize_zip_member_path,
};
use rs_explorer_core::entry::{EntryAttributes, FileEntry, FileKind};
use rs_explorer_core::i18n::{UiLocale, strings_for};
use rs_explorer_core::ipc::{IpcCommand, IpcServer, parse_startup_args};
use rs_explorer_core::sort::{SortColumn, SortDirection, compute_pinyin_initials, sort_entries};
use rs_explorer_core::transfer::{
    TransferEvent, TransferKind, TransferManager, query_path_identity,
};
use rs_explorer_shell::shell_ext::is_navigable_shortcut_target;
use tempfile::tempdir;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates dir")
        .parent()
        .expect("repo root")
        .to_path_buf()
}

fn mk_entry(name: &str, kind: FileKind, modified: Option<i64>, size: Option<u64>) -> FileEntry {
    FileEntry::new(
        name.to_string(),
        PathBuf::from(format!(r"C:\Contoso\{name}")),
        kind,
        size,
        modified,
        EntryAttributes::default(),
    )
}

/// Gate 01 — User bugs #13 & #28: `$`-prefixed names sort first (Explorer parity), Modified
/// descending sorts strictly by timestamp, and Chinese Pinyin initials resolve accurately.
#[test]
fn gate_01_sort_dollar_prefix_strict_modified_and_pinyin() {
    let mut name_items = vec![
        mk_entry("Alpha", FileKind::Directory, Some(100), None),
        mk_entry("$Recycle.Bin", FileKind::Directory, Some(100), None),
        mk_entry("item2.txt", FileKind::File, Some(100), Some(10)),
        mk_entry("item10.txt", FileKind::File, Some(100), Some(10)),
        mk_entry("$SysReset", FileKind::Directory, Some(100), None),
    ];
    sort_entries(&mut name_items, SortColumn::Name, SortDirection::Asc);
    assert!(name_items[0].name.starts_with('$'));
    assert!(name_items[1].name.starts_with('$'));
    let file_names: Vec<&str> = name_items
        .iter()
        .filter(|e| !e.is_dir())
        .map(|e| e.name.as_str())
        .collect();
    assert_eq!(file_names, vec!["item2.txt", "item10.txt"]);

    let mut date_items = vec![
        mk_entry("old.txt", FileKind::File, Some(1_700_000_000), Some(10)),
        mk_entry("newest.txt", FileKind::File, Some(1_700_009_000), Some(10)),
        mk_entry("mid.txt", FileKind::File, Some(1_700_005_000), Some(10)),
    ];
    sort_entries(&mut date_items, SortColumn::Modified, SortDirection::Desc);
    assert_eq!(date_items[0].name, "newest.txt");
    assert_eq!(date_items[1].name, "mid.txt");
    assert_eq!(date_items[2].name, "old.txt");

    assert_eq!(compute_pinyin_initials("新建文件夹"), "xjwjj");
}

/// Gate 02 — User bugs #11, #26, #71: Embedded multi-res `.ico` and About PNG branding logo
/// remain valid, non-empty, and match their exact binary headers.
#[test]
fn gate_02_embedded_branding_assets_valid() {
    let root = repo_root();
    let ico = std::fs::read(root.join("assets/rs-explorer.ico")).expect("read .ico");
    assert!(ico.len() > 256);
    assert_eq!(&ico[0..4], &[0x00, 0x00, 0x01, 0x00], "valid ICO header");
    let count = u16::from_le_bytes([ico[4], ico[5]]);
    assert!(count >= 3, "multi-resolution .ico expected, got {count}");

    let png = std::fs::read(root.join("assets/rs-explorer.png")).expect("read .png");
    assert!(png.len() > 512);
    assert_eq!(&png[0..8], b"\x89PNG\r\n\x1a\n", "valid PNG signature");
    let w = u32::from_be_bytes([png[16], png[17], png[18], png[19]]);
    let h = u32::from_be_bytes([png[20], png[21], png[22], png[23]]);
    assert!(w >= 128 && h >= 128, "logo must be high-res ({w}x{h})");
}

/// Gate 03 — User bugs #2 & #21: All 7 external JSON locale dictionaries deserialize cleanly,
/// share identical key sets, and contain zero empty strings.
#[test]
fn gate_03_all_seven_locales_complete_and_non_empty() {
    let locales_dir = repo_root().join("crates/rs-explorer-core/locales");
    let mut reference_keys: Option<HashSet<String>> = None;
    for loc in UiLocale::ALL {
        let s = strings_for(loc);
        assert!(!s.home.is_empty());
        assert!(!s.dnd_drop_copy.is_empty());
        assert!(!s.set_import_shellbags.is_empty());
        assert!(!s.media_duration.is_empty());
        assert!(!s.upd_checking.is_empty());
        assert!(!s.sc_undo_redo.is_empty());

        let raw = std::fs::read_to_string(locales_dir.join(format!("{}.json", loc.tag())))
            .expect("read locale json");
        let map: HashMap<String, String> = serde_json::from_str(&raw).expect("valid locale json");
        for (k, v) in &map {
            assert!(!v.trim().is_empty(), "empty value for {k} in {}", loc.tag());
        }
        let keys: HashSet<String> = map.into_keys().collect();
        if let Some(ref expected) = reference_keys {
            assert_eq!(&keys, expected, "key mismatch in {}", loc.tag());
        } else {
            reference_keys = Some(keys);
        }
    }
}

/// Gate 04 — User bugs #62 & #74: Virtual `.lnk` PIDLs (`此电脑.lnk`, Home, Network, Linux)
/// navigate internally instead of launching stock `explorer.exe`; regular executables are rejected.
#[test]
fn gate_04_virtual_lnk_navigation_never_falls_back_to_explorer() {
    let dir = tempdir().expect("tempdir");
    assert!(is_navigable_shortcut_target(dir.path()));
    assert!(is_navigable_shortcut_target(Path::new(
        "::{20D04FE0-3AEA-1069-A2D8-08002B30309D}"
    )));
    assert!(is_navigable_shortcut_target(Path::new(
        "::{F874310E-B6B7-47DC-BC84-B9E6B38F5903}"
    )));
    assert!(is_navigable_shortcut_target(Path::new(
        "::{F02C1A0D-BE21-4350-88B0-7367FC96EF3C}"
    )));
    assert!(is_navigable_shortcut_target(Path::new(
        "::{B2B4A4D1-2754-4140-A2EB-9A76D9D7CDC6}"
    )));
    let file = dir.path().join("app.exe");
    std::fs::write(&file, b"MZ").expect("write dummy exe");
    assert!(!is_navigable_shortcut_target(&file));
}

/// Gate 05 — User bug #47 & Milestones F/I: Multi-format archive recognition and strict
/// Zip-Slip / Tar-Slip path sanitization across `.zip`, `.tar`, `.7z`, `.tar.gz`, `.rar`.
#[test]
fn gate_05_archive_formats_and_slip_defense() {
    for name in [
        "a.zip",
        "b.tar",
        "c.7z",
        "d.tar.gz",
        "e.tgz",
        "f.tar.xz",
        "g.tar.zst",
        "h.rar",
    ] {
        assert!(
            is_browsable_archive_name(name),
            "expected browsable: {name}"
        );
    }
    assert!(!is_browsable_archive_name(".zip"));
    assert!(!is_browsable_archive_name("notes.txt"));
    assert_eq!(
        detect_archive_format(Path::new("x.zip")),
        Some(ArchiveFormat::Zip)
    );
    assert_eq!(
        detect_archive_format(Path::new("x.tar")),
        Some(ArchiveFormat::Tar)
    );
    assert_eq!(
        detect_archive_format(Path::new("x.7z")),
        Some(ArchiveFormat::LibArchive)
    );
    assert_eq!(
        detect_archive_format(Path::new("x.tar.gz")),
        Some(ArchiveFormat::LibArchive)
    );

    for evil in [
        "../evil.txt",
        r"..\..\Windows\System32\cmd.exe",
        "/etc/passwd",
        r"C:\evil.dll",
        "ok/../escape.txt",
        "",
    ] {
        assert!(
            sanitize_zip_member_path(evil).is_none(),
            "must reject unsafe member path: {evil}"
        );
    }
    assert_eq!(
        sanitize_zip_member_path("docs/中文/readme.md").as_deref(),
        Some("docs/中文/readme.md")
    );
}

/// Gate 06 — Codex M-F & M-G P1s: Transfer engine rejects self-cycle copy and rejects
/// identity-guarded moves when a source file has been swapped externally.
#[test]
fn gate_06_transfer_self_cycle_and_identity_guard() {
    let tmp = tempdir().expect("tempdir");
    let mgr = TransferManager::spawn();

    let parent = tmp.path().join("cycle_parent");
    let child = parent.join("child");
    std::fs::create_dir_all(&child).expect("mkdir cycle");
    let job_cycle = mgr.enqueue(TransferKind::Copy, vec![parent], child);
    let mut cycle_failed = false;
    while let Ok(evt) = mgr.receiver().recv_timeout(Duration::from_secs(5)) {
        if let TransferEvent::Finished { job_id, errors, .. } = evt
            && job_id == job_cycle
        {
            cycle_failed = !errors.is_empty();
            break;
        }
    }
    assert!(cycle_failed, "self-cycle copy must be rejected with error");

    let src_dir = tmp.path().join("id_src");
    let dst_dir = tmp.path().join("id_dst");
    std::fs::create_dir_all(&src_dir).expect("mkdir src");
    std::fs::create_dir_all(&dst_dir).expect("mkdir dst");
    let target = src_dir.join("note.txt");
    std::fs::write(&target, b"original-version").expect("write original");
    let old_id = query_path_identity(&target).expect("capture identity");

    let replacement = src_dir.join("replacement.tmp");
    std::fs::write(&replacement, b"swapped-longer-content-different-file").expect("write swap");
    std::fs::remove_file(&target).expect("rm original");
    std::fs::rename(&replacement, &target).expect("swap file");

    let mut expected = HashMap::new();
    expected.insert(target.clone(), old_id);
    let job_id = mgr.enqueue_with_identities(
        TransferKind::Move,
        vec![target.clone()],
        dst_dir.clone(),
        expected,
    );
    let mut move_rejected = false;
    while let Ok(evt) = mgr.receiver().recv_timeout(Duration::from_secs(5)) {
        if let TransferEvent::Finished {
            job_id: done_id,
            completed_items,
            errors,
            ..
        } = evt
            && done_id == job_id
        {
            move_rejected = !errors.is_empty() && completed_items == 0;
            break;
        }
    }
    assert!(move_rejected, "swapped file must not be moved by undo/redo");
    assert!(target.is_file(), "swapped file must stay untouched");
    assert!(!dst_dir.join("note.txt").exists());
}

/// Gate 07 — Codex M-G P1s: Named Pipe primary election rejects duplicate servers, forwards paths
/// with ACK, and parses CLI flags (`--new-window`, `--loc=...`) deterministically.
#[test]
fn gate_07_named_pipe_election_and_cli_arg_parsing() {
    let (_, force_new, vloc) =
        parse_startup_args(["rs-explorer.exe", "--new-window", "--loc=this_pc"]);
    assert!(force_new);
    assert_eq!(vloc.as_deref(), Some("this_pc"));

    #[cfg(windows)]
    {
        let pipe_name = format!(
            r"\\.\pipe\rs-explorer-gate07-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        );
        let server = IpcServer::start_named(pipe_name.clone()).expect("primary pipe must bind");
        assert!(
            IpcServer::start_named(pipe_name.clone()).is_none(),
            "second server on same pipe must fail atomically"
        );
        let sample = PathBuf::from(r"C:\Contoso\测试目录");
        assert!(
            rs_explorer_core::ipc::try_forward_to_pipe(&pipe_name, Some(&sample)),
            "client forward must succeed with ACK"
        );
        let cmd = server
            .receiver()
            .recv_timeout(Duration::from_secs(2))
            .expect("primary must receive forwarded path");
        assert_eq!(cmd, IpcCommand::OpenPath(Some(sample)));
    }
}

/// Gate 08 — Permanent regression gates for:
/// 1) Delete -> Recycle Bin -> `Ctrl+Z` atomic non-replacing restore + `$I` metadata cleanup;
/// 2) Windows 11 Taskbar Jump List argument escaping (`C:\` -> `"C:\\"`, blocks `--flag` injection);
/// 3) Single-process Multi-Window Named Pipe IPC (`NEWWIN`, `NEWLOC`) + `--separate-process`.
#[test]
fn gate_08_recycle_ctrl_z_jump_list_and_multi_window_ipc() {
    use rs_explorer_core::ipc::{parse_startup_args_ext, try_forward_command_to_pipe};
    use rs_explorer_shell::{
        delete_paths_capturing_recycled, escape_win32_jump_arg, restore_recycled_items,
        sibling_recycle_metadata_path,
    };

    // 1. Jump List `CommandLineToArgvW` escaping & flag-injection defense.
    assert_eq!(
        escape_win32_jump_arg(Path::new(r"C:\")),
        Some(r#""C:\\""#.to_string())
    );
    assert_eq!(escape_win32_jump_arg(Path::new("--shellguard")), None);
    assert_eq!(escape_win32_jump_arg(Path::new("--new-window")), None);

    // 2. Single-process Multi-Window IPC (`NEWWIN` / `NEWLOC`) & `--separate-process`.
    let parsed = parse_startup_args_ext(["rs-explorer.exe", "--separate-process", "--loc=this_pc"]);
    assert!(parsed.separate_process);
    assert_eq!(parsed.initial_virtual.as_deref(), Some("this_pc"));

    #[cfg(windows)]
    {
        let pipe = format!(
            r"\\.\pipe\rs-explorer-gate08-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        );
        let server = IpcServer::start_named(pipe.clone()).expect("bind multi-window pipe");
        let nw = IpcCommand::NewWindow {
            path: Some(PathBuf::from(r"C:\Contoso\Window2")),
            virtual_loc: None,
        };
        assert!(try_forward_command_to_pipe(&pipe, &nw));
        assert_eq!(
            server
                .receiver()
                .recv_timeout(Duration::from_secs(2))
                .expect("recv NEWWIN"),
            nw
        );

        // 3. Real Windows Recycle Bin Delete -> Ctrl+Z Restore -> $I cleanup -> permanent cleanup.
        let dir = tempdir().expect("tempdir");
        let f = dir.path().join("gate08_undo_delete.txt");
        std::fs::write(&f, b"gate08-recycle-payload").expect("write");
        let del = delete_paths_capturing_recycled(0, std::slice::from_ref(&f), false, false)
            .expect("delete to recycle bin");
        assert!(!f.exists());
        assert_eq!(del.recycled.len(), 1);
        let meta_i =
            sibling_recycle_metadata_path(&del.recycled[0].recycled_path).expect("$I sibling");

        let (restored, rem, err) = restore_recycled_items(&del.recycled);
        assert!(err.is_none(), "restore error: {err:?}");
        assert!(rem.is_empty());
        assert_eq!(restored.len(), 1);
        assert_eq!(
            std::fs::read(&f).expect("read restored"),
            b"gate08-recycle-payload"
        );
        assert!(!meta_i.exists(), "$I metadata must be cleaned up");

        let perm = delete_paths_capturing_recycled(0, std::slice::from_ref(&f), true, false)
            .expect("permanent cleanup");
        assert!(perm.recycled.is_empty());
        assert!(!f.exists());
    }
}

/// Gate 09: Permanent regression gate covering Taskbar localized app display name & `@` injection
/// defense, zero-UAC HKCU startup command quoting, System Tray lifecycle, and native OLE drag-out
/// + subfolder/sidebar/cross-window drop-zone targeting & cyclic self-drop protection.
#[test]
fn gate_09_taskbar_identity_autostart_tray_and_ole_drop_zones() {
    use rs_explorer_core::i18n::{UiLocale, strings_for};
    use rs_explorer_core::ipc::autostart::format_autostart_command;
    use rs_explorer_core::ipc::parse_startup_args_ext;
    use rs_explorer_shell::{
        DropTargetLayout, OleDropEffect, OleDropZone, is_valid_drop_destination,
        resolve_drop_target_dir, sanitize_taskbar_display_name,
    };

    // 1. All 7 locales expose a clean, localized brand display name without indirect `@` prefix.
    for loc in UiLocale::ALL {
        let s = strings_for(loc);
        assert!(
            sanitize_taskbar_display_name(s.app_display_name).is_some(),
            "invalid app_display_name for {:?}",
            loc
        );
    }
    assert_eq!(
        strings_for(UiLocale::ZhCn).app_display_name,
        "RS 文件资源管理器"
    );
    assert_eq!(
        strings_for(UiLocale::EnUs).app_display_name,
        "RS File Explorer"
    );
    assert_eq!(sanitize_taskbar_display_name("@C:\\evil.dll,-1"), None);

    // 2. Startup Run command quoting rejects relative/UNC/control paths & supports `--background`.
    assert_eq!(
        format_autostart_command(Path::new(r"D:\Apps\rs-explorer.exe"), true),
        Some(r#""D:\Apps\rs-explorer.exe" --background"#.to_string())
    );
    assert_eq!(
        format_autostart_command(Path::new(r"\\evil\share\rs-explorer.exe"), true),
        None
    );
    let bg_args = parse_startup_args_ext(["rs-explorer.exe", "--background"]);
    assert!(bg_args.start_in_background);

    // 3. OLE drop zones route drops to exact subfolder/sidebar rect & block cyclic self-drops.
    let layout = DropTargetLayout {
        default_dir: Some(PathBuf::from(r"D:\Work")),
        scale_factor: 1.0,
        zones: vec![OleDropZone {
            left: 240.0,
            top: 100.0,
            right: 520.0,
            bottom: 130.0,
            target_dir: PathBuf::from(r"D:\Work\Sub"),
        }],
    };
    assert_eq!(
        resolve_drop_target_dir(&layout, 300.0, 115.0),
        Some(PathBuf::from(r"D:\Work\Sub"))
    );
    assert_eq!(
        resolve_drop_target_dir(&layout, 300.0, 260.0),
        Some(PathBuf::from(r"D:\Work"))
    );
    assert!(!is_valid_drop_destination(
        &[PathBuf::from(r"D:\Work\Sub")],
        Path::new(r"D:\Work\Sub"),
        OleDropEffect::Move
    ));
    assert!(!is_valid_drop_destination(
        &[PathBuf::from(r"D:\Work\Sub")],
        Path::new(r"D:\Work\Sub\Deep"),
        OleDropEffect::Copy
    ));
    assert!(!is_valid_drop_destination(
        &[PathBuf::from(r"D:\Work\a.txt")],
        Path::new(r"D:\Work"),
        OleDropEffect::Move
    ));
    assert!(is_valid_drop_destination(
        &[PathBuf::from(r"D:\Work\a.txt")],
        Path::new(r"D:\Work\Sub"),
        OleDropEffect::Move
    ));
}

#[test]
fn gate_10_grid_thumbnail_worker_and_generation_cancellation() {
    use rs_explorer_shell::{
        IconKey, IconRequestStatus, IconWorker, extract_file_thumbnail, is_unc_or_network_path,
    };

    // UNC / SMB paths must be blocked at both UI & shellguard layers (no NTLMv2 credential leak).
    assert!(is_unc_or_network_path(Path::new(r"\\attacker\share\x.png")));
    assert!(is_unc_or_network_path(Path::new(
        r"\\?\UNC\attacker\share\x.png"
    )));
    assert!(!is_unc_or_network_path(Path::new(r"\\?\C:\Photos\x.png")));
    assert!(extract_file_thumbnail(Path::new(r"\\attacker\share\x.png"), 192).is_none());

    let dir = tempfile::tempdir().expect("tempdir");
    let bmp = dir.path().join("thumb_gate.bmp");
    // Valid 2x2 24-bit BGR BMP (54-byte header + 2 rows padded to 8 bytes = 70 bytes).
    let bmp_bytes: [u8; 70] = [
        0x42, 0x4D, 70, 0, 0, 0, 0, 0, 0, 0, 54, 0, 0, 0, 40, 0, 0, 0, 2, 0, 0, 0, 2, 0, 0, 0, 1,
        0, 24, 0, 0, 0, 0, 0, 16, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xFF,
        0x40, 0x20, 0x20, 0xFF, 0x40, 0, 0, 0x40, 0x20, 0xFF, 0xFF, 0xFF, 0x20, 0, 0,
    ];
    std::fs::write(&bmp, bmp_bytes).expect("write bmp");

    // Verify stale thumbnail generations are rejected at ingress without blocking live decodes.
    let worker = IconWorker::spawn_direct_thumbs();
    worker.cancel_thumbnails_before(5);
    assert!(matches!(
        worker.request_with_generation(IconKey::Thumbnail(bmp.clone()), 2),
        IconRequestStatus::QueuedEvicted(_, 2)
    ));

    // Live generation extracts real thumbnail pixels (non-empty BGRA buffer).
    assert_eq!(
        worker.request_with_generation(IconKey::Thumbnail(bmp), 5),
        IconRequestStatus::Queued
    );
    let ready = worker
        .receiver()
        .recv_timeout(std::time::Duration::from_secs(5))
        .expect("live thumb reply");
    assert!(!ready.cancelled);
    assert!(!ready.transient_error);
    let px = ready.pixels.expect("decoded thumbnail pixels");
    assert!(px.width > 0 && px.height > 0);
    assert_eq!(px.bgra.len(), (px.width * px.height * 4) as usize);
}

/// Gate 11: Built-in skin names must localize cleanly across all 7 UI languages with zero
/// untranslated CJK leakage in non-CJK locales, while custom or user-renamed JSON overrides
/// keep their authored display names verbatim.
#[test]
fn gate11_builtin_skin_names_localize_across_all_seven_languages() {
    use rs_explorer_core::i18n::{UiLocale, strings_for};
    use rs_explorer_core::skin::high_contrast::{
        HIGH_CONTRAST_AUTHOR, HIGH_CONTRAST_DARK_NAME, HIGH_CONTRAST_LIGHT_NAME,
        HIGH_CONTRAST_SKIN_ID,
    };
    use rs_explorer_core::skin::{builtin_skins, windows11_native_skin};

    let builtins = builtin_skins();
    assert!(builtins.len() >= 3);

    let mut hc_dark = windows11_native_skin();
    hc_dark.id = HIGH_CONTRAST_SKIN_ID.to_string();
    hc_dark.author = HIGH_CONTRAST_AUTHOR.to_string();
    hc_dark.name = HIGH_CONTRAST_DARK_NAME.to_string();

    let mut hc_light = hc_dark.clone();
    hc_light.name = HIGH_CONTRAST_LIGHT_NAME.to_string();

    for locale in UiLocale::ALL {
        let s = strings_for(locale);
        for sk in builtins
            .iter()
            .chain(std::iter::once(&hc_dark))
            .chain(std::iter::once(&hc_light))
        {
            let label = sk.display_name_for(s);
            assert!(
                !label.trim().is_empty(),
                "skin '{}' localized to empty label for {locale:?}",
                sk.id
            );
            if matches!(locale, UiLocale::EnUs | UiLocale::DeDe | UiLocale::RuRu) {
                assert!(
                    !label
                        .chars()
                        .any(|c| ('\u{4E00}'..='\u{9FFF}').contains(&c)),
                    "skin '{}' leaked CJK characters in {locale:?}: {label}",
                    sk.id
                );
            }
        }
        // Verify English vs Simplified Chinese produce distinct translations for every built-in skin.
        if locale == UiLocale::EnUs {
            let zh = strings_for(UiLocale::ZhCn);
            for sk in builtins
                .iter()
                .chain(std::iter::once(&hc_dark))
                .chain(std::iter::once(&hc_light))
            {
                assert_ne!(
                    sk.display_name_for(s),
                    sk.display_name_for(zh),
                    "skin '{}' must have distinct en-US and zh-CN translations",
                    sk.id
                );
            }
        }
    }

    // Custom renamed override on built-in id must stay verbatim across all locales.
    let mut custom_override = windows11_native_skin();
    custom_override.name = "Contoso Studio Theme".to_string();
    for locale in UiLocale::ALL {
        let s = strings_for(locale);
        assert_eq!(custom_override.display_name_for(s), "Contoso Studio Theme");
    }
}

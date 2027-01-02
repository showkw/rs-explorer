//! Automated Red-Team Security Anti-Regression Gates (Vulns #1–#6).
//!
//! Codifies every Red-Team vulnerability finding into permanent, deterministic behavioral &
//! source-invariant tests so security hardenings can never regress silently.

use std::path::{Path, PathBuf};

use rs_explorer_core::archive_fs::libarchive::{
    escape_bsdtar_glob, resolve_system_tar_exe, verify_safe_extracted_file,
};
use rs_explorer_core::archive_fs::sanitize_zip_member_path;
use rs_explorer_core::entry::EntryAttributes;
use rs_explorer_core::ipc::win_sec::{
    PrivateSecurityDescriptor, SE_FILE_OBJECT, create_private_directory,
    current_token_sid_and_session, current_user_sid_hash_hex, has_reparse_point_in_chain,
    is_reparse_point_path, verify_handle_owned_by_current_user, verify_handle_private_dacl,
    verify_pid_same_user_and_session,
};
use rs_explorer_core::ipc::{IpcCommand, IpcServer, try_forward_to_pipe};
use rs_explorer_core::search::{
    InstantIndex, MAX_EVERYTHING_COPYDATA_BYTES, is_valid_everything_copydata,
    load_index_from_file, save_index_to_file,
};
use rs_explorer_shell::archive::{compress_to_zip, extract_archive, open_zip_member};
use rs_explorer_shell::{
    build_terminal_launch_plan, resolve_system32_exe, resolve_windows_applet_path,
};

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
        .to_path_buf()
}

#[cfg(windows)]
fn create_test_junction(link: &Path, target: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let cmd_exe =
        resolve_system32_exe("cmd.exe").map_err(|e| format!("resolve cmd.exe failed: {e}"))?;
    let out = std::process::Command::new(cmd_exe)
        .args(["/C", "mklink", "/J"])
        .arg(link)
        .arg(target)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("spawn mklink failed: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "mklink /J exited with {:?}: {}",
            out.status.code(),
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    if !is_reparse_point_path(link) {
        return Err("created junction did not carry FILE_ATTRIBUTE_REPARSE_POINT".to_string());
    }
    Ok(())
}

#[cfg(windows)]
fn remove_test_junction(link: &Path) {
    let _ = std::fs::remove_dir(link);
}

/// Red-Team Gate 01 (Vuln #1 — High):
/// `open_in_terminal` must NEVER interpolate folder paths into PowerShell `-Command` strings
/// (defeating Unicode curly single-quote escapes `U+2018`/`U+2019`/`U+201A`/`U+201B` and `$()`),
/// and must NEVER forward `;`-containing paths to `wt.exe` subcommand splitting.
#[test]
fn redteam_01_terminal_blocks_unicode_curly_quotes_and_wt_semicolon() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let adversarial_names = [
        "rt_right_curly_\u{2019} ; Write-Output PWN ; #",
        "rt_left_curly_\u{2018} ; calc ; #",
        "rt_low_quote_\u{201A} ; whoami ; #",
        "rt_high_rev_\u{201B} ; whoami ; #",
        "rt_wt_semicolon;split-pane;calc",
        "rt_ascii_quote_'$(calc)'",
        "rt_clean_normal",
    ];

    for name in adversarial_names {
        let dir = tmp.path().join(name);
        std::fs::create_dir(&dir).expect("create adversarial dir");

        let plan = build_terminal_launch_plan(&dir).expect("terminal launch plan");
        assert!(
            plan.program.is_absolute() && plan.program.is_file(),
            "terminal executable must be an absolute existing file: {:?}",
            plan.program
        );
        assert_eq!(plan.current_dir, dir);
        for arg in &plan.args {
            let low = arg.to_string_lossy().to_ascii_lowercase();
            assert!(
                low != "-command" && !low.contains("set-location"),
                "forbidden PowerShell -Command/Set-Location interpolation detected: {:?}",
                plan.args
            );
        }

        let prog_name = plan
            .program
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        if name.contains(';') {
            assert_eq!(
                prog_name, "powershell.exe",
                "paths containing `;` must bypass wt.exe to prevent subcommand injection: {name}"
            );
            assert_eq!(plan.args, vec![std::ffi::OsString::from("-NoExit")]);
        }
    }

    // Fail-Closed on regular file or non-existent directory.
    let regular_file = tmp.path().join("not_a_dir.txt");
    std::fs::write(&regular_file, b"x").expect("write file");
    assert!(build_terminal_launch_plan(&regular_file).is_err());
    assert!(build_terminal_launch_plan(&tmp.path().join("missing_dir_xyz")).is_err());
}

/// Red-Team Gate 02 (Vuln #2 — High):
/// Archive operations must escape `bsdtar` globs, resolve absolute non-reparse `System32\tar.exe`,
/// reject escaping/reparse extracted files, and safely handle wildcard & Unicode ZIP members.
#[test]
fn redteam_02_archive_glob_escape_reparse_guard_and_absolute_tar() {
    assert_eq!(escape_bsdtar_glob("a*[b]?.txt"), "a[*][[]b][?].txt");
    assert_eq!(
        escape_bsdtar_glob("[2026] report.txt"),
        "[[]2026] report.txt"
    );

    let tar_exe = resolve_system_tar_exe().expect("resolve system32 tar.exe");
    assert!(tar_exe.is_absolute() && tar_exe.is_file());
    assert!(!is_reparse_point_path(&tar_exe));
    assert_eq!(
        tar_exe
            .file_name()
            .and_then(|s| s.to_str())
            .map(str::to_ascii_lowercase)
            .as_deref(),
        Some("tar.exe")
    );

    let tmp = tempfile::tempdir().expect("tempdir");
    let stage = tmp.path().join("stage");
    let outside = tmp.path().join("outside");
    std::fs::create_dir_all(&stage).expect("create stage");
    std::fs::create_dir_all(&outside).expect("create outside");

    let inside_file = stage.join("ok.txt");
    let outside_file = outside.join("secret.txt");
    std::fs::write(&inside_file, b"safe").expect("write inside");
    std::fs::write(&outside_file, b"secret").expect("write outside");

    assert!(verify_safe_extracted_file(&stage, &inside_file).is_ok());
    assert!(verify_safe_extracted_file(&stage, &outside_file).is_err());
    assert!(verify_safe_extracted_file(&stage, &stage.join("missing.txt")).is_err());

    // Reserved Windows device names & trailing dot/space must be rejected by archive sanitizer.
    for bad in [
        "CON",
        "nul.txt",
        "sub/COM1.log",
        "LPT9",
        "dir/file.",
        "file ",
    ] {
        assert!(
            sanitize_zip_member_path(bad).is_none(),
            "sanitize_zip_member_path MUST reject reserved/unsafe name: {bad}"
        );
    }

    #[cfg(windows)]
    {
        let evil_junction = stage.join("evil_link");
        create_test_junction(&evil_junction, &outside)
            .expect("Windows NTFS junction fixture must succeed");
        let escaped = evil_junction.join("secret.txt");
        assert!(has_reparse_point_in_chain(&escaped));
        assert!(
            verify_safe_extracted_file(&stage, &escaped).is_err(),
            "verify_safe_extracted_file MUST reject files traversed through NTFS junctions"
        );
        // Selecting a top-level junction for compression MUST fail explicitly (never empty zip!).
        assert!(
            compress_to_zip(std::slice::from_ref(&evil_junction)).is_err(),
            "compress_to_zip MUST explicitly reject top-level reparse points"
        );
        remove_test_junction(&evil_junction);
    }

    // Real ZIP round-trip with wildcard-like ASCII name and Unicode Chinese name.
    let wild = tmp.path().join("note_[1].txt");
    let unicode = tmp.path().join("红队测试_文档.txt");
    std::fs::write(&wild, b"wildcard-payload").expect("write wild");
    std::fs::write(&unicode, b"unicode-payload").expect("write unicode");

    let zip = compress_to_zip(&[wild, unicode]).expect("compress zip");
    let opened_wild = open_zip_member(&zip, "note_[1].txt").expect("open wildcard member");
    assert_eq!(std::fs::read(&opened_wild).unwrap(), b"wildcard-payload");
    let opened_uni = open_zip_member(&zip, "红队测试_文档.txt").expect("open unicode member");
    assert_eq!(std::fs::read(&opened_uni).unwrap(), b"unicode-payload");

    let extracted = extract_archive(&zip).expect("extract zip");
    assert_eq!(
        std::fs::read(extracted.join("note_[1].txt")).unwrap(),
        b"wildcard-payload"
    );
    assert_eq!(
        std::fs::read(extracted.join("红队测试_文档.txt")).unwrap(),
        b"unicode-payload"
    );
}

/// Red-Team Gate 03 (Vuln #3 — High):
/// Index cache storage must isolate per-user SID hashes with private non-inherited DACLs,
/// reject NTFS junction/reparse redirection, enforce strict drive-root binding on `drive_<X>_v2.bin`,
/// and reject tampered `FLAG_NON_ASCII` metadata bits (preserving `instant_index.rs` SAFETY).
#[test]
fn redteam_03_index_cache_sid_isolation_root_and_ascii_flag_tamper() {
    let sid_hash = current_user_sid_hash_hex().expect("current_user_sid_hash_hex");
    assert_eq!(sid_hash.len(), 16);
    assert!(
        sid_hash
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()),
        "SID hash must be 16 lowercase hex chars: {sid_hash}"
    );

    let tmp = tempfile::tempdir().expect("tempdir");
    let priv_dir = tmp.path().join(format!("priv_{sid_hash}"));
    create_private_directory(&priv_dir).expect("create_private_directory");

    #[cfg(windows)]
    {
        use std::os::windows::io::AsHandle;
        let probe = priv_dir.join("owner_probe.bin");
        std::fs::write(&probe, b"ok").expect("write probe");
        let f = std::fs::File::open(&probe).expect("open probe");
        // Re-validating an existing private directory must pass protected DACL + owner checks.
        create_private_directory(&priv_dir).expect("re-validate existing private directory");
        assert!(verify_handle_owned_by_current_user(
            f.as_handle(),
            SE_FILE_OBJECT
        ));
        assert!(
            verify_handle_private_dacl(f.as_handle(), SE_FILE_OBJECT, false),
            "files inside create_private_directory must inherit strictly user+SYSTEM-only ACEs"
        );
        let _ = std::fs::remove_file(&probe);

        // Pre-existing normal directory (inheriting parent ACL) MUST be rejected by private DACL check.
        let unpriv_dir = tmp.path().join("normal_inherited_dir");
        std::fs::create_dir(&unpriv_dir).expect("create normal dir");
        assert!(
            create_private_directory(&unpriv_dir).is_err(),
            "create_private_directory MUST reject pre-existing non-protected inherited directory"
        );

        // Pre-planted junction must fail closed in create_private_directory, save & load.
        let outside = tmp.path().join("outside_target");
        std::fs::create_dir(&outside).expect("create outside");
        let evil_dir = tmp.path().join("planted_junction");
        create_test_junction(&evil_dir, &outside)
            .expect("Windows NTFS junction fixture must succeed");
        assert!(
            create_private_directory(&evil_dir).is_err(),
            "create_private_directory MUST reject pre-planted NTFS junction"
        );
        let dummy = InstantIndex::new(PathBuf::from(r"C:\"));
        assert!(save_index_to_file(&dummy, &evil_dir.join("drive_C_v2.bin")).is_err());
        remove_test_junction(&evil_dir);
    }

    // Valid C:\ index with both ASCII and non-ASCII entries saves & loads cleanly without leftover .tmp.
    let mut idx = InstantIndex::new(PathBuf::from(r"C:\"));
    idx.push_entry(
        u32::MAX,
        "中文报告.txt",
        false,
        Some(128),
        Some(1_700_000_000),
        EntryAttributes::default(),
    )
    .expect("push non-ascii");
    let snap = priv_dir.join("drive_C_v2.bin");
    save_index_to_file(&idx, &snap).expect("save valid index");
    for entry in std::fs::read_dir(&priv_dir).expect("read priv_dir") {
        let name = entry.unwrap().file_name().to_string_lossy().into_owned();
        assert!(
            !name.ends_with(".tmp"),
            "atomic save left stale temp file: {name}"
        );
    }
    let reloaded = load_index_from_file(&snap).expect("load valid index");
    assert_eq!(reloaded.len(), 1);
    assert_eq!(reloaded.root, PathBuf::from(r"C:\"));

    // Tamper A: Forged drive root (UNC/wrong drive inside `drive_C_v2.bin`) MUST be rejected.
    let forged_snap = priv_dir.join("drive_D_v2.bin");
    let mut evil_idx = InstantIndex::new(PathBuf::from(r"\\attacker\share"));
    evil_idx.push_entry(
        u32::MAX,
        "payload.exe",
        false,
        Some(64),
        None,
        EntryAttributes::default(),
    );
    save_index_to_file(&evil_idx, &forged_snap).expect("write forged snapshot");
    let err = load_index_from_file(&forged_snap).expect_err("forged root must be rejected");
    assert_eq!(err.kind(), std::io::ErrorKind::InvalidData);

    // Tamper B: Clearing `FLAG_NON_ASCII` (bit 5 = 0x20) on a non-ASCII entry MUST be rejected.
    let mut raw = std::fs::read(&snap).expect("read valid snapshot bytes");
    let flags_offset = raw.len() - 17;
    assert_ne!(
        raw[flags_offset] & 0x20,
        0,
        "expected FLAG_NON_ASCII set on non-ASCII entry"
    );
    raw[flags_offset] &= !0x20;
    let tampered = priv_dir.join("drive_C_v2.bin");
    std::fs::write(&tampered, &raw).expect("write tampered flags");
    let err = load_index_from_file(&tampered).expect_err("tampered FLAG_NON_ASCII must fail");
    assert_eq!(err.kind(), std::io::ErrorKind::InvalidData);

    // Tamper C: Forged UNC entry name inside valid `E:\` root MUST be rejected (blocks PathBuf::push root override).
    let unc_entry_snap = priv_dir.join("drive_E_v2.bin");
    let mut unc_idx = InstantIndex::new(PathBuf::from(r"E:\"));
    unc_idx.push_entry(
        u32::MAX,
        r"\\attacker\share\evil.exe",
        false,
        Some(64),
        None,
        EntryAttributes::default(),
    );
    save_index_to_file(&unc_idx, &unc_entry_snap).expect("write unc entry snapshot");
    let err = load_index_from_file(&unc_entry_snap).expect_err("UNC entry name must be rejected");
    assert_eq!(err.kind(), std::io::ErrorKind::InvalidData);
}

/// Red-Team Gate 04 (Vuln #4 — Medium):
/// Named Pipe IPC must construct private non-inherited DACLs, fail closed on empty SID / PID 0 /
/// mismatched session, block pipe squatting (`FILE_FLAG_FIRST_PIPE_INSTANCE`), and complete
/// mutual-verified client/server forwarding.
#[test]
fn redteam_04_ipc_pipe_private_dacl_client_sqos_and_fail_closed_sid() {
    #[cfg(windows)]
    {
        assert!(
            PrivateSecurityDescriptor::for_current_user_pipe().is_some(),
            "private pipe SDDL security descriptor must construct cleanly"
        );
        assert!(
            PrivateSecurityDescriptor::for_current_user_dir().is_some(),
            "private dir SDDL security descriptor must construct cleanly"
        );

        let (my_sid, my_sess) = current_token_sid_and_session();
        assert!(!my_sid.is_empty());
        let my_pid = std::process::id();
        assert!(verify_pid_same_user_and_session(my_pid, &my_sid, my_sess));
        assert!(!verify_pid_same_user_and_session(0, &my_sid, my_sess));
        assert!(
            !verify_pid_same_user_and_session(my_pid, &[], my_sess),
            "empty SID must Fail-Closed"
        );
        assert!(!verify_pid_same_user_and_session(
            my_pid,
            &my_sid,
            my_sess.wrapping_add(1)
        ));
    }

    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let pipe_name = format!(
        r"\\.\pipe\rs-explorer-redteam-test-{}-{nonce:x}",
        std::process::id()
    );
    let server = IpcServer::start_named(pipe_name.clone()).expect("start primary secured pipe");

    // Second instance attempting to squat the exact same pipe name MUST fail.
    assert!(
        IpcServer::start_named(pipe_name.clone()).is_none(),
        "FILE_FLAG_FIRST_PIPE_INSTANCE must block duplicate pipe squatting"
    );

    let target = PathBuf::from(r"C:\Windows");
    assert!(
        try_forward_to_pipe(&pipe_name, Some(&target)),
        "verified client SQOS + server-PID check must forward cleanly to own primary"
    );
    let received = server
        .receiver()
        .recv_timeout(std::time::Duration::from_secs(2))
        .expect("receive forwarded command");
    assert_eq!(received, IpcCommand::OpenPath(Some(target)));
    drop(server);
}

/// Red-Team Gate 05 (Vuln #5 — Medium):
/// System binaries (`rundll32.exe`, `powershell.exe`, `tar.exe`) and Windows applets must resolve
/// exclusively to absolute Windows/System32 paths (immune to CWD decoy binaries), and production
/// Rust source must contain zero bare system `Command::new(...)` or unsafe script patterns.
#[test]
fn redteam_05_system32_resolution_applet_cwd_and_zero_bare_commands() {
    let rundll = resolve_system32_exe("rundll32.exe").expect("resolve rundll32");
    assert!(rundll.is_absolute() && rundll.is_file());
    assert!(resolve_system32_exe(r"..\cmd.exe").is_err());
    assert!(resolve_system32_exe("sub/cmd.exe").is_err());
    assert!(resolve_system32_exe(r"C:\Windows\System32\cmd.exe").is_err());

    let tmp = tempfile::tempdir().expect("tempdir");
    let decoy = tmp.path().join("notepad.exe");
    std::fs::write(&decoy, b"DECOY").expect("plant decoy");

    for applet in ["notepad", "services.msc", "explorer", "control"] {
        let resolved = resolve_windows_applet_path(applet).expect("resolve known applet");
        assert!(resolved.is_absolute(), "applet must be absolute: {applet}");
        assert!(
            !resolved.starts_with(tmp.path()),
            "applet {applet} must never resolve to decoy directory"
        );
    }
    assert!(resolve_windows_applet_path("evil.exe").is_err());
    assert!(resolve_windows_applet_path(r"..\notepad").is_err());
    assert!(resolve_windows_applet_path("sub/services.msc").is_err());

    // Source invariant scan across all production Rust crates.
    let root = workspace_root();
    let forbidden_bare = [
        "Command::new(\"powershell.exe\")",
        "Command::new(\"powershell\")",
        "Command::new(\"rundll32.exe\")",
        "Command::new(\"tar.exe\")",
        "Command::new(\"wt.exe\")",
        "Command::new(\"cmd.exe\")",
        "Set-Location -LiteralPath",
        "SearchOption]::AllDirectories",
    ];
    for crate_name in [
        "rs-explorer-core",
        "rs-explorer-view",
        "rs-explorer-shell",
        "rs-explorer-app",
    ] {
        let src_dir = root.join("crates").join(crate_name).join("src");
        scan_prod_rs_files(&src_dir, &forbidden_bare);
    }
}

fn strip_inline_cfg_test_blocks(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut in_test_attr = false;
    let mut skip_brace_depth = 0usize;
    for line in raw.lines() {
        let trimmed = line.trim();
        if skip_brace_depth > 0 {
            let opens = line.bytes().filter(|&b| b == b'{').count();
            let closes = line.bytes().filter(|&b| b == b'}').count();
            skip_brace_depth = skip_brace_depth
                .saturating_add(opens)
                .saturating_sub(closes);
            continue;
        }
        if trimmed.starts_with("//") {
            continue;
        }
        if trimmed.starts_with("#[cfg(test)]") {
            if trimmed.contains('{') {
                let opens = line.bytes().filter(|&b| b == b'{').count();
                let closes = line.bytes().filter(|&b| b == b'}').count();
                skip_brace_depth = opens.saturating_sub(closes);
            } else if !trimmed.ends_with(';') {
                in_test_attr = true;
            }
            continue;
        }
        if in_test_attr {
            if trimmed.is_empty() || trimmed.starts_with("#[") {
                continue;
            }
            in_test_attr = false;
            if trimmed.ends_with(';') {
                continue;
            }
            if trimmed.contains('{') {
                let opens = line.bytes().filter(|&b| b == b'{').count();
                let closes = line.bytes().filter(|&b| b == b'}').count();
                skip_brace_depth = opens.saturating_sub(closes);
                continue;
            }
        }
        out.push_str(line);
        out.push('\n');
    }
    out
}

fn scan_prod_rs_files(dir: &Path, forbidden: &[&str]) {
    for entry in std::fs::read_dir(dir).expect("read src dir") {
        let path = entry.expect("dir entry").path();
        if path.is_dir() {
            scan_prod_rs_files(&path, forbidden);
            continue;
        }
        if path.extension().and_then(|e| e.to_str()) != Some("rs") {
            continue;
        }
        let raw = std::fs::read_to_string(&path).expect("read rs");
        let prod = strip_inline_cfg_test_blocks(&raw);
        for pat in forbidden {
            assert!(
                !prod.contains(pat),
                "Red-Team forbidden pattern `{pat}` found in production code: {}",
                path.display()
            );
        }
    }
}

/// Red-Team Gate 06 (Vuln #6 — Low):
/// Everything IPC `WM_COPYDATA` callback must reject undersized headers, >32 MiB OOM payloads,
/// wrong `dwData`, unset `expected_hwnd`, and spoofed sender HWND/PID.
#[test]
fn redteam_06_everything_copydata_bounds_and_sender_validation() {
    const ID: usize = 0x5253_4558;
    assert!(!is_valid_everything_copydata(
        ID, ID, 19, 0x100, 0x100, 42, 42
    ));
    assert!(!is_valid_everything_copydata(
        ID,
        ID,
        MAX_EVERYTHING_COPYDATA_BYTES + 1,
        0x100,
        0x100,
        42,
        42
    ));
    assert!(!is_valid_everything_copydata(
        ID + 1,
        ID,
        64,
        0x100,
        0x100,
        42,
        42
    ));
    assert!(!is_valid_everything_copydata(ID, ID, 64, 0, 0, 42, 42));
    assert!(!is_valid_everything_copydata(
        ID, ID, 64, 0x999, 0x100, 99, 42
    ));
    assert!(!is_valid_everything_copydata(
        ID, ID, 64, 0x999, 0x100, 0, 0
    ));

    // Valid exact HWND match or valid non-zero matching PID within bounds.
    assert!(is_valid_everything_copydata(ID, ID, 20, 0x100, 0x100, 0, 0));
    assert!(is_valid_everything_copydata(
        ID,
        ID,
        MAX_EVERYTHING_COPYDATA_BYTES,
        0x200,
        0x100,
        42,
        42
    ));
}

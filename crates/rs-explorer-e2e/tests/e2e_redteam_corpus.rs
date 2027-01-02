//! Isolated Windows Red-Team Adversarial Corpus & Automated DLL Search-Order Hijacking Gate.
//!
//! Exercises 0-UAC real Windows adversarial scenarios in isolated temporary directories:
//! 1. Extended `\\?\` long paths (>310 chars) across enumeration & `TransferManager` copy
//! 2. NTFS Alternate Data Streams (`:secret:$DATA` rejection + `Zone.Identifier` preservation)
//! 3. Shell metacharacter filenames (`&|^%!@$()[];`) + NTFS Junction self-cycle transfer defense
//! 4. Automated DLL search-order hijacking & decoy binary audit (`EnumProcessModules`)

use std::path::{Path, PathBuf};
use std::time::Duration;

use rs_explorer_core::archive_fs::libarchive::resolve_system_tar_exe;
use rs_explorer_core::archive_fs::sanitize_zip_member_path;
use rs_explorer_core::fs_win::stream_directory_entries;
use rs_explorer_core::ipc::win_sec::is_reparse_point_path;
use rs_explorer_core::transfer::{TransferEvent, TransferKind, TransferManager};
use rs_explorer_shell::archive::{compress_to_zip, extract_archive};
use rs_explorer_shell::{resolve_system32_exe, resolve_windows_applet_path};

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
    if !out.status.success() || !is_reparse_point_path(link) {
        return Err(format!(
            "mklink /J failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(())
}

fn run_transfer_to_completion(
    mgr: &TransferManager,
    kind: TransferKind,
    sources: Vec<PathBuf>,
    target_dir: PathBuf,
) -> (usize, Vec<String>) {
    let job_id = mgr.enqueue(kind, sources, target_dir);
    let deadline = std::time::Instant::now() + Duration::from_secs(15);
    while std::time::Instant::now() < deadline {
        if let Ok(evt) = mgr.receiver().recv_timeout(Duration::from_millis(200))
            && let TransferEvent::Finished {
                job_id: done_id,
                completed_items,
                errors,
                ..
            } = evt
            && done_id == job_id
        {
            return (completed_items, errors);
        }
    }
    panic!("TransferManager job {job_id} timed out");
}

/// Adversarial Corpus 01:
/// Real `\\?\` extended long paths (>310 characters) must enumerate and copy cleanly without
/// MAX_PATH (260) truncation, corruption, or panic.
#[test]
fn corpus_01_extended_long_path_over_300_chars() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let seg = "long_segment_1234567890_abcdef";
    let mut deep = tmp.path().to_path_buf();
    for i in 0..10 {
        deep = deep.join(format!("{seg}_{i}"));
    }
    assert!(
        deep.to_string_lossy().len() > 310,
        "test path must exceed MAX_PATH=260: len={}",
        deep.to_string_lossy().len()
    );

    let ext_deep = PathBuf::from(format!(r"\\?\{}", deep.display()));
    std::fs::create_dir_all(&ext_deep).expect("create >310-char directory via extended prefix");
    let long_file = ext_deep.join("adversarial_deep_payload.txt");
    std::fs::write(&long_file, b"extended-long-path-ok").expect("write deep file");

    // Verify Win32 `stream_directory_entries` enumerates the >310-char path seamlessly.
    let mut found = Vec::new();
    stream_directory_entries(&deep, |batch| {
        found.extend(batch);
        true
    })
    .expect("stream_directory_entries on >310-char path");
    assert!(
        found
            .iter()
            .any(|e| e.name == "adversarial_deep_payload.txt"),
        "expected deep file in stream_directory results"
    );

    // Verify `TransferManager` copies from the >310-char directory cleanly.
    let out_dir = tmp.path().join("out");
    std::fs::create_dir(&out_dir).expect("mkdir out");
    let mgr = TransferManager::spawn();
    let (completed, errors) = run_transfer_to_completion(
        &mgr,
        TransferKind::Copy,
        vec![deep.join("adversarial_deep_payload.txt")],
        out_dir.clone(),
    );
    assert_eq!(completed, 1, "errors={errors:?}");
    assert!(errors.is_empty(), "errors={errors:?}");
    assert_eq!(
        std::fs::read(out_dir.join("adversarial_deep_payload.txt")).expect("read copied"),
        b"extended-long-path-ok"
    );

    let _ = std::fs::remove_dir_all(&ext_deep);
}

/// Adversarial Corpus 02:
/// NTFS Alternate Data Streams (`:` syntax) must be rejected by archive/system path validators
/// while real `Zone.Identifier` Mark-of-the-Web ADS is faithfully preserved across `TransferManager` copies.
#[test]
fn corpus_02_ntfs_ads_rejection_and_zone_identifier_preservation() {
    assert!(sanitize_zip_member_path("invoice.pdf:evil.exe").is_none());
    assert!(sanitize_zip_member_path("sub/doc.txt:Zone.Identifier:$DATA").is_none());
    assert!(resolve_system32_exe("cmd.exe:evil").is_err());
    assert!(resolve_windows_applet_path("notepad:ads").is_err());

    #[cfg(windows)]
    {
        let tmp = tempfile::tempdir().expect("tempdir");
        let src_dir = tmp.path().join("src");
        let dst_dir = tmp.path().join("dst");
        std::fs::create_dir_all(&src_dir).expect("mkdir src");
        std::fs::create_dir_all(&dst_dir).expect("mkdir dst");

        let src_file = src_dir.join("downloaded_sample.txt");
        std::fs::write(&src_file, b"main-stream-content").expect("write main stream");
        let ads_src = format!("{}:Zone.Identifier", src_file.display());
        let motw = b"[ZoneTransfer]\r\nZoneId=3\r\n";
        if std::fs::write(&ads_src, motw).is_ok() {
            let mgr = TransferManager::spawn();
            let (completed, errors) = run_transfer_to_completion(
                &mgr,
                TransferKind::Copy,
                vec![src_file],
                dst_dir.clone(),
            );
            assert_eq!(completed, 1, "errors={errors:?}");
            assert!(errors.is_empty(), "errors={errors:?}");

            let dst_file = dst_dir.join("downloaded_sample.txt");
            assert_eq!(
                std::fs::read(&dst_file).expect("read dst main"),
                b"main-stream-content"
            );
            let ads_dst = format!("{}:Zone.Identifier", dst_file.display());
            assert_eq!(
                std::fs::read(&ads_dst).expect("Zone.Identifier ADS must be preserved on copy"),
                motw
            );
        }
    }
}

/// Adversarial Corpus 03:
/// Shell metacharacter filenames (`&`, `^`, `%PATH%`, `!VAR!`, `$()`, `@`, `[]`, `;`) must
/// enumerate and archive round-trip safely without injection, and `TransferManager` must refuse
/// copying a folder into a self-descendant NTFS Junction cycle.
#[test]
fn corpus_03_shell_metacharacter_filenames_and_junction_isolation() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let corpus = tmp.path().join("meta_corpus");
    std::fs::create_dir(&corpus).expect("mkdir corpus");

    let names = [
        "a&calc.txt",
        "b^%PATH%.txt",
        "c!USERPROFILE!.txt",
        "d$(whoami).txt",
        "@atfile.txt",
        "[glob]_[1].txt",
        "semi;inject.txt",
    ];
    let mut created_paths = Vec::new();
    for name in names {
        let p = corpus.join(name);
        std::fs::write(&p, name.as_bytes()).expect("write meta file");
        created_paths.push(p);
    }

    let mut listed = Vec::new();
    stream_directory_entries(&corpus, |b| {
        listed.extend(b);
        true
    })
    .expect("list corpus");
    assert_eq!(listed.len(), names.len());

    let zip = compress_to_zip(&created_paths).expect("compress metacharacter corpus");
    let extracted = extract_archive(&zip).expect("extract metacharacter corpus");
    for name in names {
        assert_eq!(
            std::fs::read(extracted.join(name)).expect("read extracted meta file"),
            name.as_bytes()
        );
    }

    #[cfg(windows)]
    {
        // Self-cycle NTFS Junction inside source directory must NEVER cause infinite copy recursion.
        let src_tree = tmp.path().join("cycle_src");
        let dst_tree = tmp.path().join("cycle_dst");
        std::fs::create_dir_all(&src_tree).expect("mkdir src_tree");
        std::fs::create_dir_all(&dst_tree).expect("mkdir dst_tree");
        std::fs::write(src_tree.join("leaf.txt"), b"ok").expect("write leaf");

        let loop_junction = src_tree.join("self_loop");
        create_test_junction(&loop_junction, &src_tree)
            .expect("Windows NTFS junction fixture must succeed");

        let mgr = TransferManager::spawn();
        let (_completed, _errors) =
            run_transfer_to_completion(&mgr, TransferKind::Copy, vec![src_tree], dst_tree.clone());
        // Transfer MUST terminate promptly (no infinite loop) and preserve the regular leaf file.
        assert_eq!(
            std::fs::read(dst_tree.join("cycle_src").join("leaf.txt")).expect("read copied leaf"),
            b"ok"
        );
        let _ = std::fs::remove_dir(&loop_junction);
    }
}

/// Adversarial Corpus 04:
/// Automated DLL Search-Order Hijacking & Decoy Binary Audit (0 UAC).
/// Plants decoy DLLs (`version.dll`, `dwmapi.dll`, `uxtheme.dll`, `propsys.dll`, `cryptbase.dll`,
/// `dbghelp.dll`) and decoy EXEs in an isolated directory, spawns workspace binaries with CWD set
/// to that decoy directory, and asserts via Win32 `EnumProcessModules` + `GetModuleFileNameExW`
/// that ZERO modules are loaded from the decoy directory.
#[cfg(windows)]
#[test]
fn corpus_04_dll_search_order_hijack_and_decoy_binary_audit() {
    use std::os::windows::ffi::OsStringExt;
    use std::os::windows::io::AsRawHandle;
    use std::os::windows::process::CommandExt;
    use windows::Win32::Foundation::{HANDLE, HMODULE};
    use windows::Win32::System::ProcessStatus::{EnumProcessModules, GetModuleFileNameExW};

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let tmp = tempfile::tempdir().expect("tempdir");
    let decoy_dir = tmp.path().join("untrusted_cwd_decoy");
    std::fs::create_dir(&decoy_dir).expect("mkdir decoy");

    // Plant non-PE decoy DLLs and EXEs: if any binary attempted to load a DLL from CWD, Windows
    // loader would either fail with STATUS_INVALID_IMAGE_FORMAT (0xC000007B) or load it from decoy!
    for dll in [
        "version.dll",
        "dwmapi.dll",
        "uxtheme.dll",
        "propsys.dll",
        "cryptbase.dll",
        "dbghelp.dll",
        "wtsapi32.dll",
        "winhttp.dll",
    ] {
        std::fs::write(decoy_dir.join(dll), b"DECOY_DLL_PAYLOAD").expect("plant decoy dll");
    }
    for exe in ["tar.exe", "rundll32.exe", "powershell.exe", "notepad.exe"] {
        std::fs::write(decoy_dir.join(exe), b"DECOY_EXE_PAYLOAD").expect("plant decoy exe");
    }

    // 1. System resolvers must NEVER point into `decoy_dir`.
    let decoy_canon = std::fs::canonicalize(&decoy_dir).expect("canon decoy");
    for resolved in [
        resolve_system_tar_exe().expect("tar"),
        resolve_system32_exe("rundll32.exe").expect("rundll32"),
        resolve_system32_exe(r"WindowsPowerShell\v1.0\powershell.exe").expect("powershell"),
        resolve_windows_applet_path("notepad").expect("notepad"),
    ] {
        let canon = std::fs::canonicalize(&resolved).expect("canon resolved");
        assert!(
            !canon.starts_with(&decoy_canon),
            "system resolver hijacked into decoy CWD: {}",
            canon.display()
        );
    }

    // 2. Spawn `rs-explorer.exe --shellguard` (if built) with CWD=`decoy_dir`, enumerate live
    // loaded modules via Win32 `EnumProcessModules`, and assert ZERO modules from `decoy_dir`.
    let root = workspace_root();
    let mut candidates = Vec::new();
    for rel in [
        r"target\quick\rs-explorer.exe",
        r"target\debug\rs-explorer.exe",
        r"target\release\rs-explorer.exe",
    ] {
        let p = root.join(rel);
        if p.is_file() {
            candidates.push(p);
            break;
        }
    }
    assert!(
        !candidates.is_empty(),
        "expected built rs-explorer.exe under target/{{quick,debug,release}} for DLL hijack audit"
    );

    let exe = &candidates[0];
    let mut child = std::process::Command::new(exe)
        .arg("--shellguard")
        .current_dir(&decoy_dir)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .expect("spawn rs-explorer --shellguard in decoy CWD");

    std::thread::sleep(Duration::from_millis(250));
    assert!(
        child.try_wait().expect("try_wait").is_none(),
        "rs-explorer --shellguard crashed under decoy CWD (possible CWD DLL load attempt!)"
    );

    let proc_handle = HANDLE(child.as_raw_handle());
    let mut modules = vec![HMODULE::default(); 256];
    let mut needed = 0u32;
    // SAFETY: Queries loaded module handles of our live child process into valid buffer.
    let ok = unsafe {
        EnumProcessModules(
            proc_handle,
            modules.as_mut_ptr(),
            (modules.len() * std::mem::size_of::<HMODULE>()) as u32,
            &mut needed,
        )
    };
    assert!(ok.is_ok(), "EnumProcessModules failed on child process");

    let count = (needed as usize / std::mem::size_of::<HMODULE>()).min(modules.len());
    assert!(count > 0, "expected loaded modules in child process");

    let decoy_low = decoy_canon.to_string_lossy().to_ascii_lowercase();
    let mut name_buf = vec![0u16; 512];
    for &m in &modules[..count] {
        // SAFETY: Queries absolute loaded module path into fixed UTF-16 buffer.
        let len =
            unsafe { GetModuleFileNameExW(Some(proc_handle), Some(m), &mut name_buf) } as usize;
        if len > 0 && len < name_buf.len() {
            let mod_path = PathBuf::from(std::ffi::OsString::from_wide(&name_buf[..len]));
            let mod_low = std::fs::canonicalize(&mod_path)
                .unwrap_or(mod_path)
                .to_string_lossy()
                .to_ascii_lowercase();
            assert!(
                !mod_low.starts_with(&decoy_low),
                "DLL SEARCH-ORDER HIJACK DETECTED: loaded module from decoy CWD: {mod_low}"
            );
        }
    }

    // Close stdin so `--shellguard` exits cleanly on EOF.
    drop(child.stdin.take());
    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    let exited = loop {
        if let Some(st) = child.try_wait().expect("wait shellguard") {
            break Some(st);
        }
        if std::time::Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            break None;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    assert!(
        exited.is_some_and(|s| s.success()),
        "rs-explorer --shellguard did not exit cleanly after EOF: {exited:?}"
    );
}

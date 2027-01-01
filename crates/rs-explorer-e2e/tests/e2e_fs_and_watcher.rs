use std::fs;
use std::time::{Duration, Instant};

use rs_explorer_core::fs_win::{list_drives, list_known_folders, stream_directory_entries};
use rs_explorer_core::loader::{DirectoryLoader, LoadEvent};
use rs_explorer_core::watcher::DirectoryWatcher;
use rs_explorer_e2e::set_win32_file_attributes;
use tempfile::tempdir;

/// E2E #1: Large directory multi-batch streaming, early cancel, long paths (>260 chars),
/// real Win32 hidden/readonly attributes, drives, and Known Folders.
#[test]
fn e2e_streaming_large_dir_long_path_and_attributes() {
    let root = tempdir().expect("create root tempdir");

    // 1. Populate 1,200 files (> 2 streaming batches of 512) + real hidden/readonly file + dotted folder.
    for i in 0..1_200usize {
        let p = root.path().join(format!("item_{i:04}.txt"));
        fs::write(&p, b"data").expect("write item");
    }
    let dotted_dir = root.path().join("release.v2.0.final");
    fs::create_dir(&dotted_dir).expect("create dotted dir");

    let secret_file = root.path().join("hidden_ro.dat");
    fs::write(&secret_file, b"secret").expect("write secret");
    set_win32_file_attributes(&secret_file, true, true).expect("set win32 attrs");

    // Stream all entries and confirm multiple batches + exact count + attribute fidelity.
    let mut batches = 0usize;
    let mut all = Vec::new();
    let count = stream_directory_entries(root.path(), |batch| {
        batches += 1;
        all.extend(batch);
        true
    })
    .expect("stream large dir");

    assert_eq!(count, 1_202);
    assert!(
        batches >= 3,
        "expected >=3 batches for 1202 items, got {batches}"
    );

    let found_secret = all
        .iter()
        .find(|e| e.name == "hidden_ro.dat")
        .expect("secret file present");
    #[cfg(windows)]
    {
        assert!(
            found_secret.attributes.hidden,
            "Win32 HIDDEN attribute must be read"
        );
        assert!(
            found_secret.attributes.readonly,
            "Win32 READONLY attribute must be read"
        );
    }
    assert_eq!(found_secret.size, Some(6));

    let found_dotted = all
        .iter()
        .find(|e| e.name == "release.v2.0.final")
        .expect("dotted folder present");
    assert!(found_dotted.is_dir());
    assert!(found_dotted.extension.is_empty());
    assert_eq!(found_dotted.size, None);

    // Clear readonly before tempdir cleanup on Windows.
    let _ = set_win32_file_attributes(&secret_file, false, false);

    // 2. Early cancellation stops after first batch (~512 entries) instead of reading all 1,202.
    let mut cancel_batches = 0usize;
    let partial = stream_directory_entries(root.path(), |_batch| {
        cancel_batches += 1;
        false
    })
    .expect("early cancel");
    assert_eq!(cancel_batches, 1);
    assert!(
        partial < 1_202,
        "early cancel must abort enumeration immediately"
    );

    // 3. Long path (> 260 chars) enumeration via `\\?\` extended-length prefix.
    let mut deep = root.path().to_path_buf();
    for seg in 0..8 {
        deep.push(format!("long_segment_directory_{seg:02}_0123456789abcdef"));
    }
    let long_prefix_dir = {
        let raw = deep.to_string_lossy();
        std::path::PathBuf::from(format!(r"\\?\{raw}"))
    };
    fs::create_dir_all(&long_prefix_dir).expect("create >260 char nested directory");
    assert!(
        deep.to_string_lossy().len() > 260,
        "test path must exceed legacy MAX_PATH (260)"
    );
    fs::write(long_prefix_dir.join("深层长路径文件.txt"), b"ok").expect("write long-path file");

    let mut deep_items = Vec::new();
    stream_directory_entries(&deep, |b| {
        deep_items.extend(b);
        true
    })
    .expect("enumerate >260 char path without \\\\?\\ prefix");
    assert_eq!(deep_items.len(), 1);
    assert_eq!(deep_items[0].name, "深层长路径文件.txt");

    // 4. Real system drives, Windows Known Folders, native Quick Access, Recent, and Registry prefs.
    let drives = list_drives();
    assert!(!drives.is_empty(), "must detect at least one Windows drive");
    #[cfg(windows)]
    {
        let known = list_known_folders();
        assert!(!known.is_empty(), "must resolve Windows Known Folders");
        let prefs = rs_explorer_core::win_profile::read_windows_explorer_prefs();
        let qa = rs_explorer_core::win_profile::read_windows_quick_access(&drives);
        let recent = rs_explorer_core::win_profile::read_windows_recent_files(&drives, 15);
        // Quick Access may legitimately be empty if the user cleared all pins & recent folders.
        eprintln!(
            "[e2e-win-profile] prefs={prefs:?} quick_access={} recent_files={}",
            qa.len(),
            recent.len()
        );
    }
}

/// E2E #2: Multi-tab loader isolation + same-tab generation cancellation + trailing-edge watcher.
#[test]
fn e2e_loader_per_tab_isolation_and_trailing_watcher() {
    let dir_a = tempdir().expect("dir_a");
    let dir_b = tempdir().expect("dir_b");
    let dir_c = tempdir().expect("dir_c");
    fs::write(dir_a.path().join("alpha.rs"), b"a").expect("write a");
    fs::write(dir_b.path().join("beta.rs"), b"b").expect("write b");
    fs::write(dir_c.path().join("gamma.rs"), b"c").expect("write c");

    let loader = DirectoryLoader::spawn();
    let stale_a = loader.request_load(1, dir_a.path().to_path_buf());
    let fresh_a = loader.request_load(1, dir_c.path().to_path_buf());
    let gen_b = loader.request_load(2, dir_b.path().to_path_buf());
    assert!(fresh_a > stale_a);
    assert_ne!(fresh_a, gen_b);

    let (mut got_fresh_a, mut got_b) = (false, false);
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline && !(got_fresh_a && got_b) {
        if let Ok(evt) = loader.receiver().recv_timeout(Duration::from_millis(150))
            && let LoadEvent::Finished {
                tab_id, generation, ..
            } = evt
        {
            if tab_id == 1 && generation == fresh_a {
                got_fresh_a = true;
            }
            if tab_id == 2 && generation == gen_b {
                got_b = true;
            }
        }
    }
    assert!(got_fresh_a, "Tab 1 latest generation must finish");
    assert!(got_b, "Tab 2 must not be cancelled by Tab 1 reloads");

    // Trailing-edge watcher: burst writes emit after quiet window, and old watched dir stops firing.
    let watcher = DirectoryWatcher::new(Duration::from_millis(80)).expect("spawn watcher");
    watcher.watch(dir_a.path().to_path_buf());
    std::thread::sleep(Duration::from_millis(80));

    for i in 0..5 {
        fs::write(dir_a.path().join(format!("burst_{i}.tmp")), b"x").expect("burst write");
        std::thread::sleep(Duration::from_millis(15));
    }

    let change = watcher
        .receiver()
        .recv_timeout(Duration::from_secs(3))
        .expect("trailing debounce must deliver final burst notification");
    assert_eq!(change.directory, dir_a.path());

    // Switch watcher to dir_b: subsequent changes in dir_a must NOT fire for dir_a.
    watcher.watch(dir_b.path().to_path_buf());
    std::thread::sleep(Duration::from_millis(100));
    while watcher.receiver().try_recv().is_ok() {}

    fs::write(dir_a.path().join("ignored_old.txt"), b"old").expect("write old");
    fs::write(dir_b.path().join("active_new.txt"), b"new").expect("write new");

    let evt_b = watcher
        .receiver()
        .recv_timeout(Duration::from_secs(3))
        .expect("new watched dir must fire");
    assert_eq!(evt_b.directory, dir_b.path());
}

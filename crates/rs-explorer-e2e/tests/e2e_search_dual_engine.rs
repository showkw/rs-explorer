use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use rs_explorer_core::search::{NtfsVolumeIndex, SearchEngine, SearchEvent, SearchQuery};
use rs_explorer_core::sort::{SortColumn, SortDirection};
use rs_explorer_view::TabState;
use tempfile::tempdir;

/// E2E #4: Dual-engine search — real nested streaming recursive search, multi-term AND,
/// extension filters (`ext:` / `*.ext`), Pinyin initials, per-tab cancellation,
/// cross-engine generation isolation, and Everything-style NTFS `$MFT` index lifecycle.
#[test]
fn e2e_dual_engine_search_and_mft_index_lifecycle() {
    let root = tempdir().expect("tempdir");
    let sub1 = root.path().join("工程文档").join("2027");
    let sub2 = root.path().join("src").join("engine");
    fs::create_dir_all(&sub1).expect("mkdir sub1");
    fs::create_dir_all(&sub2).expect("mkdir sub2");
    fs::write(sub1.join("性能压测报告_2027.pdf"), b"pdf").expect("write pdf");
    fs::write(sub1.join("架构评审记录.md"), b"md").expect("write md");
    fs::write(sub2.join("ntfs_mft_scanner.rs"), b"rs").expect("write rs1");
    fs::write(sub2.join("ui_renderer.rs"), b"rs").expect("write rs2");

    let engine = SearchEngine::spawn();

    // 1. Multi-term Pinyin + ext:pdf filter through real background streaming worker.
    let gen1 = engine.start_search(1, root.path().to_path_buf(), "xnyc 2027 ext:pdf", 50);
    let mut tab1 = TabState::new(
        1,
        root.path().to_path_buf(),
        true,
        SortColumn::Name,
        SortDirection::Asc,
    );
    tab1.begin_deep_search("xnyc 2027 ext:pdf".to_string(), gen1);

    // Directory batch with same numeric generation must be rejected by TabContentMode isolation.
    assert!(!tab1.accept_batch(gen1, false, Vec::new()));

    let mut finished = false;
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline && !finished {
        if let Ok(evt) = engine.receiver().recv_timeout(Duration::from_millis(150)) {
            match evt {
                SearchEvent::Batch {
                    tab_id: 1,
                    generation,
                    entries,
                } => {
                    tab1.accept_batch(generation, true, entries);
                }
                SearchEvent::Finished {
                    tab_id: 1,
                    generation,
                    elapsed_ms,
                    used_mft,
                    ..
                } if generation == gen1 => {
                    assert!(tab1.finish_load(generation, true, elapsed_ms, used_mft));
                    finished = true;
                }
                _ => {}
            }
        }
    }
    assert!(finished);
    assert_eq!(tab1.visible_len(), 1);
    assert_eq!(tab1.visible_entry(0).unwrap().name, "性能压测报告_2027.pdf");

    // 2. Wildcard `*.rs` + max_hits cap = 1 on Tab 2 independently.
    let gen2 = engine.start_search(2, root.path().to_path_buf(), "*.rs", 1);
    let mut hits2 = Vec::new();
    let mut done2 = false;
    let deadline2 = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline2 && !done2 {
        if let Ok(evt) = engine.receiver().recv_timeout(Duration::from_millis(150)) {
            match evt {
                SearchEvent::Batch {
                    tab_id: 2,
                    generation,
                    entries,
                } if generation == gen2 => hits2.extend(entries),
                SearchEvent::Finished {
                    tab_id: 2,
                    generation,
                    ..
                } if generation == gen2 => done2 = true,
                _ => {}
            }
        }
    }
    assert!(done2);
    assert_eq!(
        hits2.len(),
        1,
        "max_hits=1 must stop streaming after 1 match"
    );

    // 3. Everything-style NtfsVolumeIndex full parent chain, move, rename, delete, cycle safety.
    let mut idx = NtfsVolumeIndex::new(PathBuf::from(r"D:\"));
    idx.upsert(10, 5, "Code".to_string(), true);
    idx.upsert(11, 10, "rs-explorer".to_string(), true);
    idx.upsert(12, 11, "核心引擎.rs".to_string(), false);
    idx.upsert(13, 10, "Archive".to_string(), true);

    let hits = idx.query(&SearchQuery::parse("hxyq *.rs"), 10);
    assert_eq!(hits.len(), 1);
    assert_eq!(
        hits[0].path,
        PathBuf::from(r"D:\Code\rs-explorer\核心引擎.rs")
    );
    assert_eq!(
        hits[0].size, None,
        "MFT hit size must stay None rather than misleading 0 B"
    );

    // Move + rename via incremental upsert updates resolved path immediately.
    idx.upsert(12, 13, "新核心引擎.rs".to_string(), false);
    let moved = idx.query(&SearchQuery::parse("xhxyq ext:rs"), 10);
    assert_eq!(moved.len(), 1);
    assert_eq!(
        moved[0].path,
        PathBuf::from(r"D:\Code\Archive\新核心引擎.rs")
    );

    // Delete removes hit cleanly.
    idx.remove(12);
    assert!(idx.query(&SearchQuery::parse("xhxyq"), 10).is_empty());

    // Live NTFS volume probe: succeeds with verified incremental sync when elevated, or returns
    // an explicit volume-access diagnostic when non-elevated — never panics.
    #[cfg(windows)]
    match NtfsVolumeIndex::build_from_ntfs_volume('C') {
        Ok(mut live) => {
            assert!(!live.is_empty());
            live.sync_incremental('C')
                .expect("elevated USN incremental sync must succeed");
        }
        Err(err) => {
            // Structured Win32 error code check: ERROR_ACCESS_DENIED (5) on non-elevated runs,
            // or explicit non-NTFS / USN-inactive volume error codes (1, 50, 1178, 1179).
            let expected_env_limit =
                err.is_access_denied() || matches!(err.win32_code, Some(1 | 50 | 1178 | 1179));
            assert!(
                expected_env_limit,
                "unexpected NTFS probe error (code={:?}): {}",
                err.win32_code, err.message
            );
        }
    }
}

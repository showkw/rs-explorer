use std::path::PathBuf;
use std::time::{Duration, Instant};

use crate::entry::{EntryAttributes, FileEntry, FileKind};
use crate::search::{InstantIndex, NtfsVolumeIndex, SearchEngine, SearchEvent, SearchQuery};

#[test]
fn streaming_recursive_search_finds_nested_files_without_elevation() {
    let dir = tempfile::tempdir().expect("tempdir");
    let nested = dir.path().join("子目录").join("深层");
    std::fs::create_dir_all(&nested).expect("mkdir");
    std::fs::write(nested.join("核心架构.rs"), b"pub fn ok() {}").expect("write");
    std::fs::write(nested.join("readme.md"), b"# hi").expect("write");

    let engine = SearchEngine::spawn();
    let gen_id = engine.start_search(1, dir.path().to_path_buf(), "hxjg *.rs", 100);

    let mut hits = Vec::new();
    let mut finished = false;
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline && !finished {
        if let Ok(evt) = engine.receiver().recv_timeout(Duration::from_millis(200)) {
            match evt {
                SearchEvent::Batch {
                    generation,
                    entries,
                    ..
                } if generation == gen_id => hits.extend(entries),
                SearchEvent::Finished { generation, .. } if generation == gen_id => {
                    finished = true;
                }
                _ => {}
            }
        }
    }
    assert!(finished);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].name, "核心架构.rs");
}

#[test]
fn everything_and_flow_query_supports_or_not_range_regex_and_fuzzy_scoring() {
    #[cfg(windows)]
    let (root, dir_dev, dir_repo, dir_nm, dir_docs) = (
        PathBuf::from(r"C:\"),
        PathBuf::from(r"C:\Users\dev"),
        PathBuf::from(r"C:\Users\dev\rs-explorer"),
        PathBuf::from(r"C:\Users\dev\node_modules"),
        PathBuf::from(r"C:\Users\dev\docs"),
    );
    #[cfg(not(windows))]
    let (root, dir_dev, dir_repo, dir_nm, dir_docs) = (
        PathBuf::from("/c"),
        PathBuf::from("/c/Users/dev"),
        PathBuf::from("/c/Users/dev/rs-explorer"),
        PathBuf::from("/c/Users/dev/node_modules"),
        PathBuf::from("/c/Users/dev/docs"),
    );
    let mut idx = InstantIndex::new(root);
    idx.insert_path_entry(
        &dir_dev,
        ".codex",
        true,
        None,
        Some(1_700_000_000),
        EntryAttributes::default(),
    );
    idx.insert_path_entry(
        &dir_repo,
        "win_profile.rs",
        false,
        Some(12 * 1024),
        Some(1_700_000_100),
        EntryAttributes::default(),
    );
    idx.insert_path_entry(
        &dir_nm,
        "win_profile.rs",
        false,
        Some(4096),
        Some(1_700_000_200),
        EntryAttributes::default(),
    );
    idx.insert_path_entry(
        &dir_docs,
        "架构设计_2027.pdf",
        false,
        Some(5 * 1024 * 1024),
        Some(1_700_000_300),
        EntryAttributes::default(),
    );

    // 3-gram sub-ms lookup for `.codex`
    let q1 = SearchQuery::parse(".codex");
    let h1 = idx.query_ranked(&q1, None, 20, true, false);
    assert_eq!(h1.len(), 1);
    assert_eq!(h1[0].1.name, ".codex");

    // Flow Launcher fuzzy acronym `wprof` + Everything `!path:node_modules` exclusion
    let q2 = SearchQuery::parse("wprof ext:rs !path:node_modules");
    let h2 = idx.query_ranked(&q2, None, 20, true, false);
    assert_eq!(h2.len(), 1);
    assert!(h2[0].1.path.to_string_lossy().contains("rs-explorer"));

    // Everything OR + size range
    let q3 = SearchQuery::parse("codex|架构 size:1mb..10mb");
    let h3 = idx.query_ranked(&q3, None, 20, true, false);
    assert_eq!(h3.len(), 1);
    assert_eq!(h3[0].1.name, "架构设计_2027.pdf");

    // Regex search
    let q4 = SearchQuery::parse(r"regex:^win_.*\.rs$");
    let h4 = idx.query_ranked(&q4, None, 20, true, false);
    assert_eq!(h4.len(), 2);

    // Atomic disk persistence round-trip
    let tmp = tempfile::tempdir().expect("tempdir");
    let bin = tmp.path().join("idx.bin");
    idx.save_to_file(&bin).expect("save index");
    let loaded = InstantIndex::load_from_file(&bin).expect("load index");
    assert_eq!(loaded.len(), idx.len());
    let h5 = loaded.query_ranked(&SearchQuery::parse(".codex"), None, 10, true, false);
    assert_eq!(h5.len(), 1);
}

#[test]
fn size_filter_distinguishes_strict_and_inclusive_bounds() {
    let zero = FileEntry::new(
        "empty.txt".into(),
        PathBuf::from("empty.txt"),
        FileKind::File,
        Some(0),
        None,
        EntryAttributes::default(),
    );
    let one_kb = FileEntry::new(
        "exact.txt".into(),
        PathBuf::from("exact.txt"),
        FileKind::File,
        Some(1024),
        None,
        EntryAttributes::default(),
    );
    assert!(!SearchQuery::parse("size:>0").matches_entry(&zero));
    assert!(SearchQuery::parse("size:>=0").matches_entry(&zero));
    assert!(!SearchQuery::parse("size:<1kb").matches_entry(&one_kb));
    assert!(SearchQuery::parse("size:<=1kb").matches_entry(&one_kb));
    assert!(SearchQuery::parse("size:512b..2kb").matches_entry(&one_kb));
}

#[test]
fn mft_query_filtered_honors_hidden_and_super_hidden_attributes() {
    let mut idx = NtfsVolumeIndex::new(PathBuf::from(r"C:\"));
    idx.upsert_with_attrs(1, 1, "normal.txt".into(), false, EntryAttributes::default());
    idx.upsert_with_attrs(
        2,
        1,
        "secret.txt".into(),
        false,
        EntryAttributes {
            hidden: true,
            ..EntryAttributes::default()
        },
    );
    idx.upsert_with_attrs(
        3,
        1,
        "os.txt".into(),
        false,
        EntryAttributes {
            hidden: true,
            system: true,
            ..EntryAttributes::default()
        },
    );
    idx.upsert_with_attrs(
        4,
        4,
        ".hidden_dir".into(),
        true,
        EntryAttributes {
            hidden: true,
            ..EntryAttributes::default()
        },
    );
    idx.upsert_with_attrs(
        5,
        4,
        "inside_hidden.txt".into(),
        false,
        EntryAttributes::default(),
    );
    let q = SearchQuery::parse("ext:txt");
    assert_eq!(idx.query_filtered(&q, 10, false, false).len(), 1);
    assert_eq!(idx.query_filtered(&q, 10, true, false).len(), 3);
    assert_eq!(idx.query_filtered(&q, 10, true, true).len(), 4);
}

#[test]
fn skip_low_priority_subtrees_matches_folder_but_skips_deep_junk_on_volume_walk() {
    use crossbeam_channel::unbounded;
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;

    let tmp = tempfile::tempdir().expect("tempdir");
    let nm = tmp.path().join("node_modules");
    std::fs::create_dir_all(&nm).expect("mkdir node_modules");
    std::fs::write(nm.join("deep_junk_pkg.js"), b"x").expect("write junk");
    std::fs::write(tmp.path().join("app_main.js"), b"y").expect("write app");

    let q_js = SearchQuery::parse("ext:js");
    let cancel = Arc::new(AtomicBool::new(false));
    let (tx, rx) = unbounded();
    let (hits_skip, _) = crate::search::walker::run_parallel_priority_search(
        1,
        1,
        &[tmp.path().to_path_buf()],
        &q_js,
        100,
        true,
        true,
        &cancel,
        &tx,
        None,
        true,
    );
    drop(tx);
    let names_skip: Vec<String> = rx
        .iter()
        .flat_map(|e| match e {
            SearchEvent::Batch { entries, .. } => entries,
            _ => Vec::new(),
        })
        .map(|e| e.name)
        .collect();
    assert_eq!(hits_skip, 1);
    assert_eq!(names_skip, vec!["app_main.js".to_string()]);

    // Searching explicitly inside `node_modules` (`skip_low_priority_subtrees = false`) MUST find it.
    let (tx2, rx2) = unbounded();
    let (hits_full, _) = crate::search::walker::run_parallel_priority_search(
        1,
        2,
        &[nm],
        &q_js,
        100,
        true,
        true,
        &cancel,
        &tx2,
        None,
        false,
    );
    drop(tx2);
    let names_full: Vec<String> = rx2
        .iter()
        .flat_map(|e| match e {
            SearchEvent::Batch { entries, .. } => entries,
            _ => Vec::new(),
        })
        .map(|e| e.name)
        .collect();
    assert_eq!(hits_full, 1);
    assert_eq!(names_full, vec!["deep_junk_pkg.js".to_string()]);
}

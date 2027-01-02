use std::fs;

use tempfile::tempdir;

use super::{ConflictAction, ConflictDecision, TransferEvent, TransferKind, TransferManager};

fn wait_finished(mgr: &TransferManager, job_id: u64) -> TransferEvent {
    loop {
        let evt = mgr.receiver().recv().expect("transfer event");
        if let TransferEvent::Finished { job_id: id, .. } = &evt
            && *id == job_id
        {
            return evt;
        }
    }
}

#[test]
fn copies_nested_tree_duplicates_in_place_and_moves_atomically() {
    let root = tempdir().expect("tempdir");
    let src_dir = root.path().join("src_tree");
    let sub_dir = src_dir.join("sub");
    let dst_dir = root.path().join("dst");
    fs::create_dir_all(&sub_dir).expect("mkdir sub");
    fs::create_dir_all(&dst_dir).expect("mkdir dst");
    let file_a = src_dir.join("hello.txt");
    let file_b = sub_dir.join("nested.bin");
    fs::write(&file_a, b"hello rs-explorer").expect("write a");
    fs::write(&file_b, vec![0xAB; 4096]).expect("write b");

    let mgr = TransferManager::spawn();

    // 1. Copy nested directory tree to another folder.
    let copy_id = mgr.enqueue(TransferKind::Copy, vec![src_dir.clone()], dst_dir.clone());
    match wait_finished(&mgr, copy_id) {
        TransferEvent::Finished {
            completed_items,
            cancelled,
            errors,
            ..
        } => {
            assert!(!cancelled);
            assert!(errors.is_empty(), "{errors:?}");
            assert_eq!(completed_items, 2);
        }
        _ => panic!("expected Finished"),
    }
    assert_eq!(
        fs::read(dst_dir.join("src_tree").join("hello.txt")).unwrap(),
        b"hello rs-explorer"
    );
    assert_eq!(
        fs::read(dst_dir.join("src_tree").join("sub").join("nested.bin")).unwrap(),
        vec![0xAB; 4096]
    );

    // 2. Same-folder copy auto-renames preserving extension without conflict prompt.
    let dup_id = mgr.enqueue(TransferKind::Copy, vec![file_a], src_dir.clone());
    match wait_finished(&mgr, dup_id) {
        TransferEvent::Finished {
            completed_items,
            errors,
            ..
        } => {
            assert!(errors.is_empty(), "{errors:?}");
            assert_eq!(completed_items, 1);
        }
        _ => panic!("expected Finished"),
    }
    assert!(src_dir.join("hello (2).txt").is_file());

    // 3. Same-volume move removes source and preserves destination.
    let move_src = src_dir.join("hello (2).txt");
    let move_id = mgr.enqueue(TransferKind::Move, vec![move_src.clone()], dst_dir.clone());
    match wait_finished(&mgr, move_id) {
        TransferEvent::Finished {
            completed_items,
            errors,
            ..
        } => {
            assert!(errors.is_empty(), "{errors:?}");
            assert_eq!(completed_items, 1);
        }
        _ => panic!("expected Finished"),
    }
    assert!(!move_src.exists());
    assert!(dst_dir.join("hello (2).txt").is_file());
}

#[test]
fn resolves_conflicts_apply_to_all_and_rejects_self_descendant_cycle() {
    let root = tempdir().expect("tempdir");
    let a = root.path().join("a");
    let b = root.path().join("b");
    fs::create_dir_all(&a).expect("mkdir a");
    fs::create_dir_all(&b).expect("mkdir b");
    fs::write(a.join("doc1.txt"), b"new-1").expect("write src1");
    fs::write(a.join("doc2.txt"), b"new-2").expect("write src2");
    fs::write(b.join("doc1.txt"), b"old-1").expect("write dst1");
    fs::write(b.join("doc2.txt"), b"old-2").expect("write dst2");

    let mgr = TransferManager::spawn();

    // Skip + apply_to_all skips both files after a single conflict prompt.
    let id_skip = mgr.enqueue(
        TransferKind::Copy,
        vec![a.join("doc1.txt"), a.join("doc2.txt")],
        b.clone(),
    );
    let mut prompts = 0usize;
    loop {
        match mgr.receiver().recv().expect("event") {
            TransferEvent::Progress(p) if p.job_id == id_skip && p.conflict.is_some() => {
                prompts += 1;
                mgr.resolve_conflict(
                    id_skip,
                    ConflictDecision {
                        action: ConflictAction::Skip,
                        apply_to_all: true,
                    },
                );
            }
            TransferEvent::Finished {
                job_id,
                completed_items,
                skipped_items,
                errors,
                ..
            } if job_id == id_skip => {
                assert!(errors.is_empty(), "{errors:?}");
                assert_eq!(completed_items, 0);
                assert_eq!(skipped_items, 2);
                break;
            }
            _ => {}
        }
    }
    assert_eq!(prompts, 1);
    assert_eq!(fs::read(b.join("doc1.txt")).unwrap(), b"old-1");

    // KeepBoth keeps old file untouched and creates `doc1 (2).txt`.
    let id_keep = mgr.enqueue(TransferKind::Copy, vec![a.join("doc1.txt")], b.clone());
    loop {
        match mgr.receiver().recv().expect("event") {
            TransferEvent::Progress(p) if p.job_id == id_keep && p.conflict.is_some() => {
                mgr.resolve_conflict(
                    id_keep,
                    ConflictDecision {
                        action: ConflictAction::KeepBoth,
                        apply_to_all: false,
                    },
                );
            }
            TransferEvent::Finished { job_id, errors, .. } if job_id == id_keep => {
                assert!(errors.is_empty(), "{errors:?}");
                break;
            }
            _ => {}
        }
    }
    assert_eq!(fs::read(b.join("doc1.txt")).unwrap(), b"old-1");
    assert_eq!(fs::read(b.join("doc1 (2).txt")).unwrap(), b"new-1");

    // Replace overwrites existing destination cleanly AND marks `undo_incomplete = true` so
    // lossy overwrites are never recorded as safely undoable deletions.
    let id_rep = mgr.enqueue(TransferKind::Copy, vec![a.join("doc1.txt")], b.clone());
    loop {
        match mgr.receiver().recv().expect("event") {
            TransferEvent::Progress(p) if p.job_id == id_rep && p.conflict.is_some() => {
                mgr.resolve_conflict(
                    id_rep,
                    ConflictDecision {
                        action: ConflictAction::Replace,
                        apply_to_all: false,
                    },
                );
            }
            TransferEvent::Finished {
                job_id,
                errors,
                completed_top_level,
                undo_incomplete,
                ..
            } if job_id == id_rep => {
                assert!(errors.is_empty(), "{errors:?}");
                assert!(
                    undo_incomplete,
                    "Replace overwrite must mark undo_incomplete"
                );
                assert!(completed_top_level.is_empty());
                break;
            }
            _ => {}
        }
    }
    assert_eq!(fs::read(b.join("doc1.txt")).unwrap(), b"new-1");

    // Self-descendant copy must be rejected cleanly without recursion.
    let sub = a.join("nested");
    fs::create_dir_all(&sub).expect("mkdir sub");
    let cyc_id = mgr.enqueue(TransferKind::Copy, vec![a], sub);
    match wait_finished(&mgr, cyc_id) {
        TransferEvent::Finished {
            completed_items,
            errors,
            ..
        } => {
            assert_eq!(completed_items, 0);
            assert!(!errors.is_empty());
        }
        _ => panic!("expected Finished"),
    }
}

#[test]
fn cancel_cleans_up_staging_files_without_corrupting_destination() {
    let root = tempdir().expect("tempdir");
    let src = root.path().join("big.bin");
    let dst = root.path().join("out");
    fs::create_dir_all(&dst).expect("mkdir out");
    fs::write(&src, vec![0x55; 4 * 1024 * 1024]).expect("write 4MB");

    let mgr = TransferManager::spawn();
    let job_id = mgr.enqueue(TransferKind::Copy, vec![src], dst.clone());
    mgr.cancel(job_id);
    match wait_finished(&mgr, job_id) {
        TransferEvent::Finished { cancelled, .. } => assert!(cancelled),
        _ => panic!("expected Finished"),
    }
    // Verify no orphan `.rsx-part-*.tmp` files remain in destination.
    for entry in fs::read_dir(&dst).expect("read dst").flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        assert!(!name.starts_with(".rsx-part-"), "orphan temp file: {name}");
    }
}

#[test]
fn replace_aborts_when_destination_changes_after_confirmation() {
    let root = tempdir().expect("tempdir");
    let src_dir = root.path().join("src");
    let dst_dir = root.path().join("dst");
    fs::create_dir_all(&src_dir).expect("mkdir src");
    fs::create_dir_all(&dst_dir).expect("mkdir dst");
    let src_file = src_dir.join("report.txt");
    let dst_file = dst_dir.join("report.txt");
    fs::write(&src_file, b"incoming-copy-payload").expect("write src");
    fs::write(&dst_file, b"old-v1").expect("write dst v1");

    let mgr = TransferManager::spawn();
    let job_id = mgr.enqueue(TransferKind::Copy, vec![src_file], dst_dir.clone());
    loop {
        match mgr.receiver().recv().expect("event") {
            TransferEvent::Progress(p) if p.job_id == job_id && p.conflict.is_some() => {
                // Another application saves a newer version while the conflict prompt is open.
                fs::write(&dst_file, b"newer-concurrent-save-v2").expect("write dst v2");
                mgr.resolve_conflict(
                    job_id,
                    ConflictDecision {
                        action: ConflictAction::Replace,
                        apply_to_all: false,
                    },
                );
            }
            TransferEvent::Finished {
                job_id: id,
                completed_items,
                errors,
                ..
            } if id == job_id => {
                assert_eq!(completed_items, 0);
                assert!(!errors.is_empty(), "expected change detection error");
                break;
            }
            _ => {}
        }
    }
    assert_eq!(
        fs::read(&dst_file).expect("read dst"),
        b"newer-concurrent-save-v2",
        "concurrently updated destination must remain intact"
    );
    for entry in fs::read_dir(&dst_dir).expect("read dst dir").flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        assert!(!name.starts_with(".rsx-part-"), "orphan temp file: {name}");
    }
}

#[test]
fn deep_directory_tree_transfers_iteratively_beyond_max_path() {
    use super::path_util::long_path;

    let root = tempdir().expect("tempdir");
    let src_root = root.path().join("deep_src");
    let dst_root = root.path().join("deep_dst");
    fs::create_dir_all(&dst_root).expect("mkdir dst");

    // 180 nested levels exceeds legacy MAX_PATH (~360+ chars) and exercises iterative scanning/copy.
    let mut cur = src_root.clone();
    for _ in 0..180 {
        cur = cur.join("a");
    }
    fs::create_dir_all(long_path(&cur).as_ref()).expect("mkdir deep tree");
    let leaf = cur.join("leaf.txt");
    fs::write(long_path(&leaf).as_ref(), b"deep-leaf-ok").expect("write leaf");

    let mgr = TransferManager::spawn();
    let copy_id = mgr.enqueue(TransferKind::Copy, vec![src_root.clone()], dst_root.clone());
    match wait_finished(&mgr, copy_id) {
        TransferEvent::Finished {
            completed_items,
            cancelled,
            errors,
            ..
        } => {
            assert!(!cancelled);
            assert!(errors.is_empty(), "{errors:?}");
            assert_eq!(completed_items, 1);
        }
        _ => panic!("expected Finished"),
    }

    let mut copied_leaf = dst_root.join("deep_src");
    for _ in 0..180 {
        copied_leaf = copied_leaf.join("a");
    }
    copied_leaf = copied_leaf.join("leaf.txt");
    assert_eq!(
        fs::read(long_path(&copied_leaf).as_ref()).expect("read copied leaf"),
        b"deep-leaf-ok"
    );

    // Clean up extended-length trees cleanly before TempDir drops.
    let _ = fs::remove_dir_all(long_path(&src_root).as_ref());
    let _ = fs::remove_dir_all(long_path(&dst_root).as_ref());
}

#[test]
fn move_with_expected_identity_refuses_externally_replaced_source() {
    use super::query_path_identity;
    use std::collections::HashMap;

    let root = tempdir().expect("tempdir");
    let src_dir = root.path().join("src");
    let dst_dir = root.path().join("dst");
    fs::create_dir_all(&src_dir).expect("mkdir src");
    fs::create_dir_all(&dst_dir).expect("mkdir dst");
    let target = src_dir.join("note.txt");
    fs::write(&target, b"original-v1").expect("write v1");
    let old_id = query_path_identity(&target).expect("query id");

    // External app replaces the file with completely different user content.
    fs::write(&target, b"unrelated-newer-user-file-v2").expect("write v2");

    let mut expected = HashMap::new();
    expected.insert(target.clone(), old_id);
    let mgr = TransferManager::spawn();
    let job_id = mgr.enqueue_with_identities(
        TransferKind::Move,
        vec![target.clone()],
        dst_dir.clone(),
        expected,
    );
    match wait_finished(&mgr, job_id) {
        TransferEvent::Finished {
            completed_items,
            errors,
            ..
        } => {
            assert_eq!(completed_items, 0);
            assert!(!errors.is_empty(), "expected identity mismatch error");
        }
        _ => panic!("expected Finished"),
    }
    assert_eq!(
        fs::read(&target).expect("read untouched"),
        b"unrelated-newer-user-file-v2"
    );
    assert!(!dst_dir.join("note.txt").exists());
}

use std::fs;
use std::path::{Path, PathBuf};

use tempfile::tempdir;

use crate::ops::FileOpOutcome;
use crate::worker::recycle::{
    delete_paths_capturing_recycled, redo_recycle_items, restore_recycled_items,
    sibling_recycle_metadata_path, sibling_recycle_metadata_path_for_sid,
};

#[test]
fn sibling_recycle_metadata_path_validates_strictly() {
    let sid = "S-1-5-21-1000";
    let valid = Path::new(r"C:\$Recycle.Bin\S-1-5-21-1000\$R12AB34.txt");
    assert_eq!(
        sibling_recycle_metadata_path_for_sid(valid, Some(sid)),
        Some(PathBuf::from(r"C:\$Recycle.Bin\S-1-5-21-1000\$I12AB34.txt"))
    );
    assert_eq!(
        sibling_recycle_metadata_path_for_sid(
            Path::new(r"C:\$Recycle.Bin\S-1-5-21-9999\$R12AB34.txt"),
            Some(sid),
        ),
        None
    );
    assert_eq!(
        sibling_recycle_metadata_path_for_sid(
            Path::new(r"C:\Users\Contoso\Downloads\$Recycle.Bin\S-1-5-21-1000\$R12AB34.txt"),
            Some(sid),
        ),
        None
    );
    assert_eq!(
        sibling_recycle_metadata_path_for_sid(
            Path::new(r"C:\$Recycle.Bin\S-1-5-21-1000\$R12AB34.txt:ads"),
            Some(sid),
        ),
        None
    );
    assert_eq!(
        sibling_recycle_metadata_path_for_sid(
            Path::new(r"C:\$Recycle.Bin\S-1-5-21-1000\$I12AB34.txt"),
            Some(sid),
        ),
        None
    );
    // UNC paths MUST be rejected so restore never touches remote SMB shares.
    assert_eq!(
        sibling_recycle_metadata_path_for_sid(
            Path::new(r"\\attacker\share\$Recycle.Bin\S-1-5-21-1000\$R12AB34.txt"),
            Some(sid),
        ),
        None
    );
}

#[cfg(windows)]
#[test]
fn real_recycle_bin_delete_then_ctrl_z_restore_and_ctrl_y_redo_round_trip() {
    let dir = tempdir().expect("tempdir");
    let file = dir.path().join("ctrl_z_restore_gate.txt");
    fs::write(&file, b"hello recycle undo").expect("write");

    let del = delete_paths_capturing_recycled(0, std::slice::from_ref(&file), false, false)
        .expect("recycle delete must succeed");
    assert_eq!(del.outcome, FileOpOutcome::Completed(1));
    assert!(!file.exists());
    assert_eq!(del.recycled.len(), 1);
    let meta_i =
        sibling_recycle_metadata_path(&del.recycled[0].recycled_path).expect("valid $I sibling");

    // Collision protection: recreating a file at original_path MUST block restore overwrite.
    fs::write(&file, b"fresh replacement").expect("write collision");
    let (r_col, rem_col, err_col) = restore_recycled_items(&del.recycled);
    assert!(r_col.is_empty());
    assert_eq!(rem_col.len(), 1);
    assert!(err_col.is_some());
    assert_eq!(
        fs::read(&file).expect("collision untouched"),
        b"fresh replacement"
    );
    fs::remove_file(&file).expect("clear collision");

    // Ctrl+Z Restore: file returns with exact bytes & `$I` metadata is cleaned up.
    let (restored, rem, err) = restore_recycled_items(&del.recycled);
    assert!(err.is_none(), "restore error: {err:?}");
    assert!(rem.is_empty());
    assert_eq!(restored.len(), 1);
    assert_eq!(
        fs::read(&file).expect("read restored"),
        b"hello recycle undo"
    );
    assert!(!meta_i.exists(), "$I metadata must be cleaned up");

    // Directory swap protection on Ctrl+Y Redo (`same_object` identity check).
    let folder = dir.path().join("undo_folder");
    fs::create_dir(&folder).expect("mkdir");
    let del_dir = delete_paths_capturing_recycled(0, std::slice::from_ref(&folder), false, false)
        .expect("recycle dir");
    assert_eq!(del_dir.recycled.len(), 1);
    let (restored_dir, _, err_dir) = restore_recycled_items(&del_dir.recycled);
    assert!(err_dir.is_none());
    assert!(restored_dir[0].identity.is_some());

    fs::remove_dir(&folder).expect("remove original dir");
    fs::create_dir(&folder).expect("recreate unrelated dir");
    let precious = folder.join("important.txt");
    fs::write(&precious, b"do not delete").expect("write precious");
    let (redo_rec, redo_rem, redo_err) = redo_recycle_items(0, &restored_dir);
    assert!(redo_rec.is_empty(), "swapped dir must NOT be recycled");
    assert_eq!(redo_rem.len(), 1);
    assert!(redo_err.is_some());
    assert!(precious.is_file());

    let perm = delete_paths_capturing_recycled(0, std::slice::from_ref(&file), true, false)
        .expect("permanent cleanup");
    assert!(perm.recycled.is_empty());
    assert!(!file.exists());
}

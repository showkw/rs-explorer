use std::io::Write;
use tempfile::tempdir;

use super::*;

/// Build a minimal valid uncompressed (stored) ZIP file with the given `(name, data)` entries.
fn write_test_zip(dest: &Path, items: &[(&str, &[u8])]) {
    let mut f = File::create(dest).expect("create zip");
    let mut cd = Vec::new();
    let mut offset = 0u32;

    for &(name, data) in items {
        let nb = name.as_bytes();
        let mut lfh = Vec::new();
        lfh.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        lfh.extend_from_slice(&20u16.to_le_bytes());
        lfh.extend_from_slice(&0x0800u16.to_le_bytes());
        lfh.extend_from_slice(&0u16.to_le_bytes()); // store
        lfh.extend_from_slice(&0u16.to_le_bytes());
        lfh.extend_from_slice(&0x5821u16.to_le_bytes());
        lfh.extend_from_slice(&0u32.to_le_bytes());
        lfh.extend_from_slice(&(data.len() as u32).to_le_bytes());
        lfh.extend_from_slice(&(data.len() as u32).to_le_bytes());
        lfh.extend_from_slice(&(nb.len() as u16).to_le_bytes());
        lfh.extend_from_slice(&0u16.to_le_bytes());
        lfh.extend_from_slice(nb);
        f.write_all(&lfh).expect("lfh");
        f.write_all(data).expect("data");

        cd.extend_from_slice(&SIG_CD_HEADER.to_le_bytes());
        cd.extend_from_slice(&20u16.to_le_bytes());
        cd.extend_from_slice(&20u16.to_le_bytes());
        cd.extend_from_slice(&0x0800u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0x5821u16.to_le_bytes());
        cd.extend_from_slice(&0u32.to_le_bytes());
        cd.extend_from_slice(&(data.len() as u32).to_le_bytes());
        cd.extend_from_slice(&(data.len() as u32).to_le_bytes());
        cd.extend_from_slice(&(nb.len() as u16).to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u32.to_le_bytes());
        cd.extend_from_slice(&offset.to_le_bytes());
        cd.extend_from_slice(nb);

        offset += (lfh.len() + data.len()) as u32;
    }

    let cd_size = cd.len() as u32;
    f.write_all(&cd).expect("cd");
    let mut eocd = Vec::new();
    eocd.extend_from_slice(&SIG_EOCD.to_le_bytes());
    eocd.extend_from_slice(&0u16.to_le_bytes());
    eocd.extend_from_slice(&0u16.to_le_bytes());
    eocd.extend_from_slice(&(items.len() as u16).to_le_bytes());
    eocd.extend_from_slice(&(items.len() as u16).to_le_bytes());
    eocd.extend_from_slice(&cd_size.to_le_bytes());
    eocd.extend_from_slice(&offset.to_le_bytes());
    eocd.extend_from_slice(&0u16.to_le_bytes());
    f.write_all(&eocd).expect("eocd");
}

#[test]
fn browses_nested_zip_entries_and_blocks_zip_slip() {
    let dir = tempdir().expect("tempdir");
    let zip_path = dir.path().join("demo.zip");
    write_test_zip(
        &zip_path,
        &[
            ("README.md", b"hello"),
            ("src/main.rs", b"fn main() {}"),
            ("src/ui/mod.rs", b"// ui"),
            ("../evil.exe", b"bad"),
        ],
    );

    assert_eq!(
        split_zip_virtual_path(&zip_path),
        Some((zip_path.clone(), String::new()))
    );
    assert_eq!(
        split_zip_virtual_path(&zip_path.join("src").join("ui")),
        Some((zip_path.clone(), "src/ui".to_string()))
    );

    let root_items = list_zip_directory(&zip_path, "").expect("list root");
    let root_names: Vec<&str> = root_items.iter().map(|e| e.name.as_str()).collect();
    assert!(root_names.contains(&"README.md"));
    assert!(root_names.contains(&"src"));
    assert!(!root_names.iter().any(|n| n.contains("evil")));

    let src_items = read_zip_directory(&zip_path, "src").expect("list src");
    let src_names: Vec<&str> = src_items.iter().map(|e| e.name.as_str()).collect();
    assert!(src_names.contains(&"main.rs"));
    assert!(src_names.contains(&"ui"));
}

#[test]
fn rejects_zip64_offset_overflow_and_truncated_central_directory() {
    let dir = tempdir().expect("tempdir");

    // 1) ZIP64 locator with u64::MAX offset must return Err cleanly without overflow panic.
    let z64_bad = dir.path().join("z64_overflow.zip");
    let mut raw = Vec::new();
    raw.extend_from_slice(&SIG_ZIP64_LOCATOR.to_le_bytes());
    raw.extend_from_slice(&0u32.to_le_bytes());
    raw.extend_from_slice(&u64::MAX.to_le_bytes());
    raw.extend_from_slice(&1u32.to_le_bytes());
    raw.extend_from_slice(&SIG_EOCD.to_le_bytes());
    raw.extend_from_slice(&[0u8; 4]);
    raw.extend_from_slice(&0xFFFFu16.to_le_bytes());
    raw.extend_from_slice(&0xFFFFu16.to_le_bytes());
    raw.extend_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
    raw.extend_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
    raw.extend_from_slice(&0u16.to_le_bytes());
    std::fs::write(&z64_bad, &raw).expect("write z64 bad");
    assert!(list_zip_directory(&z64_bad, "").is_err());

    // 2) Truncated central directory claiming 2 records when only 10 bytes exist must error.
    let trunc = dir.path().join("truncated.zip");
    let mut tr = vec![0u8; 10];
    tr.extend_from_slice(&SIG_EOCD.to_le_bytes());
    tr.extend_from_slice(&[0u8; 4]);
    tr.extend_from_slice(&2u16.to_le_bytes());
    tr.extend_from_slice(&2u16.to_le_bytes());
    tr.extend_from_slice(&10u32.to_le_bytes());
    tr.extend_from_slice(&0u32.to_le_bytes());
    tr.extend_from_slice(&0u16.to_le_bytes());
    std::fs::write(&trunc, &tr).expect("write truncated");
    assert!(list_zip_directory(&trunc, "").is_err());
}

#[test]
fn sanitizer_rejects_traversal_drive_absolute_and_nul() {
    assert_eq!(
        sanitize_zip_member_path("./src/main.rs"),
        Some("src/main.rs".to_string())
    );
    assert_eq!(
        sanitize_zip_member_path("a\\b\\c.txt"),
        Some("a/b/c.txt".to_string())
    );
    assert_eq!(sanitize_zip_member_path("../evil"), None);
    assert_eq!(sanitize_zip_member_path("a/../b"), None);
    assert_eq!(sanitize_zip_member_path("/etc/passwd"), None);
    assert_eq!(sanitize_zip_member_path("\\Windows\\win.ini"), None);
    assert_eq!(sanitize_zip_member_path("C:\\evil.exe"), None);
    assert_eq!(sanitize_zip_member_path("foo:ads.txt"), None);
    assert_eq!(sanitize_zip_member_path("bad\0name"), None);
}

use tempfile::tempdir;

use super::*;

fn write_tar_entry(out: &mut Vec<u8>, name: &str, data: &[u8], typeflag: u8) {
    let mut hdr = [0u8; TAR_BLOCK_SIZE];
    let nb = name.as_bytes();
    hdr[..nb.len().min(100)].copy_from_slice(&nb[..nb.len().min(100)]);
    hdr[100..107].copy_from_slice(b"0000644");
    let sz = format!("{:011o}\0", data.len());
    hdr[124..136].copy_from_slice(sz.as_bytes());
    hdr[136..148].copy_from_slice(b"14700000000\0");
    hdr[148..156].copy_from_slice(b"        ");
    hdr[156] = typeflag;
    hdr[257..263].copy_from_slice(b"ustar\0");
    hdr[263..265].copy_from_slice(b"00");
    let sum: u32 = hdr.iter().map(|&b| u32::from(b)).sum();
    let chk = format!("{sum:06o}\0 ");
    hdr[148..156].copy_from_slice(chk.as_bytes());
    out.extend_from_slice(&hdr);
    out.extend_from_slice(data);
    let pad = (TAR_BLOCK_SIZE - (data.len() % TAR_BLOCK_SIZE)) % TAR_BLOCK_SIZE;
    out.extend(std::iter::repeat_n(0u8, pad));
}

#[test]
fn browses_tar_blocks_tar_slip_and_extracts_single_member() {
    let dir = tempdir().expect("tempdir");
    let tar_path = dir.path().join("release.tar");
    let mut raw = Vec::new();
    write_tar_entry(&mut raw, "README.md", b"hello tar", b'0');
    write_tar_entry(&mut raw, "src/app.rs", b"fn main() {}", b'0');
    write_tar_entry(&mut raw, "../evil.sh", b"bad", b'0');
    raw.extend(std::iter::repeat_n(0u8, TAR_BLOCK_SIZE * 2));
    std::fs::write(&tar_path, &raw).expect("write tar");

    let mut root_items = Vec::new();
    stream_tar_directory(
        &tar_path,
        "",
        |mut b| {
            root_items.append(&mut b);
            true
        },
        || false,
    )
    .expect("list root");
    let names: Vec<&str> = root_items.iter().map(|e| e.name.as_str()).collect();
    assert!(names.contains(&"README.md"));
    assert!(names.contains(&"src"));
    assert!(!names.iter().any(|n| n.contains("evil")));

    let extracted = dir.path().join("out_app.rs");
    assert!(extract_tar_member_to_file(&tar_path, "src/app.rs", &extracted).expect("extract"));
    assert_eq!(std::fs::read(&extracted).unwrap(), b"fn main() {}");

    let dup_tar = dir.path().join("dup.tar");
    let mut dup_raw = Vec::new();
    write_tar_entry(&mut dup_raw, "notes.txt", b"v1-old", b'0');
    write_tar_entry(&mut dup_raw, "notes.txt", b"v2-latest", b'0');
    dup_raw.extend(std::iter::repeat_n(0u8, TAR_BLOCK_SIZE * 2));
    std::fs::write(&dup_tar, &dup_raw).expect("write dup tar");
    let dup_out = dir.path().join("notes.txt");
    assert!(extract_tar_member_to_file(&dup_tar, "notes.txt", &dup_out).expect("extract dup"));
    assert_eq!(std::fs::read(&dup_out).unwrap(), b"v2-latest");

    // PAX size= followed by GNU LongName must consume LongName using its OWN hdr_size, not PAX size!
    let pax_gnu_tar = dir.path().join("pax_gnu.tar");
    let mut pg = Vec::new();
    write_tar_entry(&mut pg, "PaxHeader", b"11 size=12\n", b'x');
    write_tar_entry(&mut pg, "././@LongLink", b"deep/long_name.txt\0", b'L');
    write_tar_entry(&mut pg, "ignored", b"twelve_bytes", b'0');
    pg.extend(std::iter::repeat_n(0u8, TAR_BLOCK_SIZE * 2));
    std::fs::write(&pax_gnu_tar, &pg).expect("write pax+gnu tar");
    let pg_out = dir.path().join("long_name.txt");
    assert!(
        extract_tar_member_to_file(&pax_gnu_tar, "deep/long_name.txt", &pg_out).expect("extract")
    );
    assert_eq!(std::fs::read(&pg_out).unwrap(), b"twelve_bytes");

    let mut pax = PaxOverrides::default();
    assert!(parse_pax_records(b"1 a=b\n", &mut pax).is_err());
    let overflow_b256 = [0x80, 0x00, 0x00, 0x01, 0, 0, 0, 0, 0, 0, 0, 0];
    assert_eq!(parse_tar_number(&overflow_b256), None);
}

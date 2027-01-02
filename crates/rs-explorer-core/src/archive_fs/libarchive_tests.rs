use std::path::Path;
use tempfile::tempdir;

use super::*;
use crate::archive_fs::{
    ArchiveFormat, detect_archive_format, extract_archive_member, is_browsable_archive_name,
    is_zip_ext, read_zip_directory, split_zip_virtual_path, split_zip_virtual_path_lexical,
};

#[test]
fn detects_all_extended_archive_extensions_and_splits_virtual_paths() {
    for name in [
        "demo.zip",
        "backup.tar",
        "pack.7z",
        "release.tar.gz",
        "release.TAR.GZ",
        "bundle.tgz",
        "kernel.tar.xz",
        "fast.tar.zst",
        "legacy.rar",
    ] {
        assert!(
            is_browsable_archive_name(name),
            "expected browsable archive: {name}"
        );
        assert!(is_zip_ext(Path::new(name)), "expected is_zip_ext: {name}");
    }

    for non_archive in [
        "plain.gz",
        "plain.xz",
        "plain.zst",
        "notes.txt",
        ".zip",
        ".tar.gz",
        "archive.tar.gz.bak",
    ] {
        assert!(
            !is_browsable_archive_name(non_archive),
            "expected non-browsable: {non_archive}"
        );
    }

    assert_eq!(
        detect_archive_format(Path::new("C:\\a\\demo.zip")),
        Some(ArchiveFormat::Zip)
    );
    assert_eq!(
        detect_archive_format(Path::new("C:\\a\\demo.tar")),
        Some(ArchiveFormat::Tar)
    );
    for p in [
        "C:\\a\\pack.7z",
        "C:\\a\\src.tar.gz",
        "C:\\a\\src.tgz",
        "C:\\a\\src.tar.xz",
        "C:\\a\\src.tar.zst",
        "C:\\a\\src.rar",
    ] {
        assert_eq!(
            detect_archive_format(Path::new(p)),
            Some(ArchiveFormat::LibArchive),
            "wrong format for {p}"
        );
    }

    let virt = Path::new(r"D:\archives\release.tar.gz\src\ui\mod.rs");
    assert_eq!(
        split_zip_virtual_path_lexical(virt),
        Some((
            PathBuf::from(r"D:\archives\release.tar.gz"),
            "src/ui/mod.rs".to_string()
        ))
    );

    let seven_z = Path::new(r"D:\data\assets.7z\textures\hero.png");
    assert_eq!(
        split_zip_virtual_path_lexical(seven_z),
        Some((
            PathBuf::from(r"D:\data\assets.7z"),
            "textures/hero.png".to_string()
        ))
    );
}

#[test]
fn parses_tar_verbose_lines_with_spaces_unicode_dirs_and_rejects_tar_slip() {
    // Spaces (including multiple consecutive spaces) + English month + year
    let e1 = parse_tar_verbose_line(
        "-rw-rw-rw-  0 0      0          42 May 15  2020 docs/hello   world.txt",
    )
    .expect("parse spaced file");
    assert_eq!(e1.path, "docs/hello   world.txt");
    assert!(!e1.is_dir);
    assert_eq!(e1.size, 42);
    assert!(e1.modified.is_some());

    // Chinese locale month + Unicode filename + leading space preservation
    let e2 = parse_tar_verbose_line(
        "-rw-rw-rw-  0 0      0        1024 1月 02 14:02 sub dir/中文 说明.md",
    )
    .expect("parse unicode file");
    assert_eq!(e2.path, "sub dir/中文 说明.md");
    assert!(!e2.is_dir);
    assert_eq!(e2.size, 1024);
    assert!(e2.modified.is_some());

    // Explicit directory entry
    let d1 = parse_tar_verbose_line("drwxrwxrwx  0 0      0           0 Jan 02 14:02 sub dir/")
        .expect("parse dir");
    assert_eq!(d1.path, "sub dir");
    assert!(d1.is_dir);
    assert_eq!(d1.size, 0);

    // ISO date format support
    let iso = parse_tar_verbose_line("-rw-r--r-- 1 1000 1000 77 2024-07-04 09:30 notes/todo.txt")
        .expect("parse iso date");
    assert_eq!(iso.path, "notes/todo.txt");
    assert_eq!(iso.size, 77);
    assert!(iso.modified.is_some());

    // Reject Tar-Slip (`..`), absolute paths, drive letters, NUL bytes, symlinks, and hardlinks!
    for dangerous in [
        "-rw-rw-rw-  0 0      0          10 Jan 02 14:02 ../evil.exe",
        "-rw-rw-rw-  0 0      0          10 Jan 02 14:02 sub/../../escape.dll",
        "-rw-rw-rw-  0 0      0          10 Jan 02 14:02 /etc/passwd",
        "-rw-rw-rw-  0 0      0          10 Jan 02 14:02 \\Windows\\System32\\cmd.exe",
        "-rw-rw-rw-  0 0      0          10 Jan 02 14:02 C:/evil.bat",
        "-rw-rw-rw-  0 0      0          10 Jan 02 14:02 bad\0name.txt",
        "lrwxrwxrwx  0 0      0           0 Jan 02 14:02 link.txt -> ../secret.txt",
        "hrw-rw-rw-  0 0      0           0 Jan 02 14:02 hard.txt link to other.txt",
        "prw-r--r--  0 0      0           0 Jan 02 14:02 named_pipe",
    ] {
        assert!(
            parse_tar_verbose_line(dangerous).is_none(),
            "must reject dangerous line: {dangerous}"
        );
    }
}

#[test]
fn real_tar_gz_round_trip_browse_and_safe_single_member_extract() {
    let tar_exe = resolve_system_tar_exe().expect("Windows System32 tar.exe must exist");
    assert!(tar_exe.is_absolute());

    let dir = tempdir().expect("tempdir");
    let src_dir = dir.path().join("src_tree");
    std::fs::create_dir_all(src_dir.join("nested dir")).expect("mkdir");
    std::fs::write(src_dir.join("README.md"), b"hello tar.gz").expect("write readme");
    std::fs::write(
        src_dir.join("nested dir").join("[2026] report 01.txt"),
        b"nested payload bytes",
    )
    .expect("write nested");

    let archive = dir.path().join("sample.tar.gz");
    let status = build_tar_command(&tar_exe)
        .arg("-czf")
        .arg(&archive)
        .arg("-C")
        .arg(&src_dir)
        .arg("README.md")
        .arg("nested dir")
        .status()
        .expect("create tar.gz");
    assert!(status.success(), "tar.exe -czf failed");

    // Verify filesystem-backed virtual path splitting
    assert_eq!(
        split_zip_virtual_path(&archive),
        Some((archive.clone(), String::new()))
    );
    assert_eq!(
        split_zip_virtual_path(&archive.join("nested dir")),
        Some((archive.clone(), "nested dir".to_string()))
    );

    // Browse root
    let root_entries = read_zip_directory(&archive, "").expect("browse tar.gz root");
    let root_names: Vec<&str> = root_entries.iter().map(|e| e.name.as_str()).collect();
    assert!(root_names.contains(&"README.md"), "root={root_names:?}");
    assert!(root_names.contains(&"nested dir"), "root={root_names:?}");

    // Browse nested directory
    let sub_entries = read_zip_directory(&archive, "nested dir").expect("browse nested dir");
    let sub_names: Vec<&str> = sub_entries.iter().map(|e| e.name.as_str()).collect();
    assert!(
        sub_names.contains(&"[2026] report 01.txt"),
        "sub={sub_names:?}"
    );

    // Safe single-member extraction (including brackets & spaces)
    let extracted = extract_libarchive_member_to_temp(&archive, "nested dir/[2026] report 01.txt")
        .expect("extract bracketed single member");
    assert_eq!(
        std::fs::read(&extracted).expect("read extracted"),
        b"nested payload bytes"
    );
    let _ = std::fs::remove_dir_all(extracted.parent().expect("publish dir"));

    // Unconditionally verify UTF-8 Chinese archive browsing & extraction on every host codepage
    // (`en-US` CI runners and `zh-CN` desktops alike) using a pure-Rust USTAR `.tar` fixture.
    let parsed_cn =
        parse_tar_verbose_line("-rw-r--r-- 0 0 0 10 Jan 01 2026 nested dir/中文文档.txt")
            .expect("parse utf8 cn tar line");
    assert_eq!(parsed_cn.path, "nested dir/中文文档.txt");

    let cn_tar = dir.path().join("sample_utf8.tar");
    let cn_payload = b"utf8-cn-ok";
    let mut tar_bytes = vec![0u8; 512 * 4];
    let name_bytes = "nested dir/中文文档.txt".as_bytes();
    tar_bytes[..name_bytes.len()].copy_from_slice(name_bytes);
    tar_bytes[100..107].copy_from_slice(b"0000644");
    tar_bytes[124..135].copy_from_slice(format!("{:011o}", cn_payload.len()).as_bytes());
    tar_bytes[156] = b'0';
    tar_bytes[257..263].copy_from_slice(b"ustar\0");
    tar_bytes[263..265].copy_from_slice(b"00");
    tar_bytes[148..156].copy_from_slice(b"        ");
    let cksum: u32 = tar_bytes[..512].iter().map(|&b| u32::from(b)).sum();
    tar_bytes[148..154].copy_from_slice(format!("{cksum:06o}").as_bytes());
    tar_bytes[154] = 0;
    tar_bytes[155] = b' ';
    tar_bytes[512..512 + cn_payload.len()].copy_from_slice(cn_payload);
    std::fs::write(&cn_tar, &tar_bytes).expect("write utf8 tar");

    let cn_entries = read_zip_directory(&cn_tar, "nested dir").expect("browse utf8 tar");
    assert!(
        cn_entries.iter().any(|e| e.name == "中文文档.txt"),
        "expected UTF-8 member in pure-Rust TAR listing: {cn_entries:?}"
    );
    let extracted_cn = dir.path().join("cn_out.txt");
    let found_cn = crate::archive_fs::tar::extract_tar_member_to_file(
        &cn_tar,
        "nested dir/中文文档.txt",
        &extracted_cn,
    )
    .expect("extract utf8 tar member");
    assert!(found_cn);
    assert_eq!(std::fs::read(&extracted_cn).expect("read cn"), cn_payload);

    // Verify `.7z` archive browsing and extraction via built-in libarchive
    let seven_z = dir.path().join("sample.7z");
    let st7 = build_tar_command(&tar_exe)
        .arg("-a")
        .arg("-cf")
        .arg(&seven_z)
        .arg("-C")
        .arg(&src_dir)
        .arg("README.md")
        .arg("nested dir")
        .status()
        .expect("create 7z");
    assert!(st7.success(), "tar.exe -a -cf .7z failed");
    let root_7z = read_zip_directory(&seven_z, "").expect("browse 7z root");
    assert!(root_7z.iter().any(|e| e.name == "README.md"));
    let ext_7z = extract_archive_member(&seven_z, "README.md").expect("extract 7z member");
    assert_eq!(std::fs::read(&ext_7z).expect("read 7z"), b"hello tar.gz");
    let _ = std::fs::remove_dir_all(ext_7z.parent().expect("publish dir"));

    // Reject Tar-Slip / flag injection paths during extraction
    assert!(extract_libarchive_member_to_temp(&archive, "../escape.txt").is_err());
    assert!(extract_libarchive_member_to_temp(&archive, "/abs/path.txt").is_err());
    assert!(extract_libarchive_member_to_temp(&archive, "C:/win.ini").is_err());
}

#[cfg(windows)]
#[test]
fn bounded_command_enforces_timeout_and_stdout_cap() {
    let sys_root = std::env::var_os("SystemRoot")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));

    // 1) Stdout cap: `cmd /C echo` producing > 8 bytes fails with InvalidData.
    let cmd_exe = sys_root.join("System32").join("cmd.exe");
    let mut cap_cmd = build_tar_command(&cmd_exe);
    cap_cmd.args(["/C", "echo 0123456789abcdef0123456789"]);
    let err = match run_bounded_command(cap_cmd, Duration::from_secs(5), 8, &mut || false) {
        Ok(_) => panic!("must fail on stdout cap"),
        Err(e) => e,
    };
    assert_eq!(err.kind(), io::ErrorKind::InvalidData);

    // 2) Timeout: `ping -n 6 127.0.0.1` killed cleanly before completing.
    let ping_exe = sys_root.join("System32").join("PING.EXE");
    let mut slow_cmd = build_tar_command(&ping_exe);
    slow_cmd.args(["-n", "6", "127.0.0.1"]);
    let err =
        match run_bounded_command(slow_cmd, Duration::from_millis(150), 64 * 1024, &mut || {
            false
        }) {
            Ok(_) => panic!("must time out"),
            Err(e) => e,
        };
    assert_eq!(err.kind(), io::ErrorKind::TimedOut);
}

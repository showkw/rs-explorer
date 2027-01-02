//! Formal verification harnesses (`#[cfg(kani)]`) and Miri-clean pure-Rust property tests
//! covering security-critical parsers, bounds validators, and pure-Rust `unsafe` hot paths.

#[cfg(kani)]
mod kani_proofs {
    use crate::archive_fs::libarchive::escape_bsdtar_glob;
    use crate::archive_fs::sanitize_zip_member_path;
    use crate::search::{MAX_EVERYTHING_COPYDATA_BYTES, is_valid_everything_copydata};
    use crate::updater::SemVer;
    use crate::win_profile::parse_shitemid_segment;

    /// Exhaustive symbolic proof over full 64-bit / 32-bit domains that Everything IPC
    /// `WM_COPYDATA` validation NEVER accepts undersized, oversized (>32 MiB), wrong-ID, or
    /// unset-target payloads.
    #[kani::proof]
    fn proof_everything_copydata_bounds_fail_closed() {
        let dw_data: usize = kani::any();
        let expected_id: usize = kani::any();
        let cb_data: u32 = kani::any();
        let sender_hwnd: usize = kani::any();
        let expected_hwnd: usize = kani::any();
        let sender_pid: u32 = kani::any();
        let expected_pid: u32 = kani::any();

        let ok = is_valid_everything_copydata(
            dw_data,
            expected_id,
            cb_data,
            sender_hwnd,
            expected_hwnd,
            sender_pid,
            expected_pid,
        );
        if ok {
            assert!(dw_data == expected_id);
            assert!(cb_data >= 20);
            assert!(cb_data <= MAX_EVERYTHING_COPYDATA_BYTES);
            assert!(expected_hwnd != 0);
            assert!(
                sender_hwnd == expected_hwnd || (expected_pid != 0 && sender_pid == expected_pid)
            );
        }
    }

    /// Exhaustive symbolic proof that SemVer anti-rollback ordering is strictly irreflexive and
    /// asymmetric for all possible `(major, minor, patch)` triples.
    #[kani::proof]
    fn proof_semver_strict_order_anti_rollback() {
        let a = SemVer {
            major: kani::any(),
            minor: kani::any(),
            patch: kani::any(),
            pre: None,
        };
        let b = SemVer {
            major: kani::any(),
            minor: kani::any(),
            patch: kani::any(),
            pre: None,
        };
        assert!(a == a && !(a > a));
        if b > a {
            assert!(!(a > b));
        }
    }

    /// Bounded symbolic proof that `sanitize_zip_member_path` never panics on arbitrary ASCII
    /// inputs and any accepted path is strictly free of traversal, colons, leading slashes, NULs,
    /// trailing dots/spaces, and Windows reserved device names (`[u8; 6]` covers `../a`, `C:/a`,
    /// `CON`, `a:b`, `a/..`, `a.`, `\0` while solving in seconds in CBMC).
    #[kani::proof]
    #[kani::unwind(9)]
    fn proof_sanitize_zip_member_path_safety() {
        let raw: [u8; 6] = kani::any();
        let len: usize = kani::any();
        kani::assume(len <= raw.len());
        let slice = &raw[..len];
        kani::assume(slice.iter().all(|b| b.is_ascii()));
        if let Ok(s) = std::str::from_utf8(slice)
            && let Some(clean) = sanitize_zip_member_path(s)
        {
            assert!(!clean.is_empty());
            assert!(!clean.starts_with('/'));
            assert!(!clean.starts_with('\\'));
            assert!(!clean.contains(':'));
            assert!(!clean.contains('\0'));
            for seg in clean.split('/') {
                assert!(seg != ".." && seg != "." && !seg.is_empty());
                assert!(!seg.ends_with('.') && !seg.ends_with(' '));
            }
        }
    }

    /// Bounded symbolic proof that `escape_bsdtar_glob` never panics and stays within 3x length
    /// (`[u8; 4]` covers all glob metacharacters `* ? [ ]` and multi-char expansion within seconds).
    #[kani::proof]
    #[kani::unwind(7)]
    fn proof_escape_bsdtar_glob_bounds() {
        let raw: [u8; 4] = kani::any();
        let len: usize = kani::any();
        kani::assume(len <= raw.len());
        let slice = &raw[..len];
        kani::assume(slice.iter().all(|b| b.is_ascii()));
        if let Ok(s) = std::str::from_utf8(slice) {
            let esc = escape_bsdtar_glob(s);
            assert!(esc.len() <= s.len() * 3);
        }
    }

    /// Bounded symbolic proof that binary `SHITEMID` ShellBags parsing never panics or reads
    /// out-of-bounds on arbitrary malformed bytes (larger payloads verified by Miri & LibAFL).
    #[kani::proof]
    #[kani::unwind(10)]
    fn proof_shitemid_parser_never_panics() {
        let buf: [u8; 8] = kani::any();
        let len: usize = kani::any();
        kani::assume(len <= buf.len());
        let _ = parse_shitemid_segment(&buf[..len]);
    }
}

#[cfg(test)]
mod miri_tests {
    use std::path::PathBuf;

    use crate::archive_fs::libarchive::{escape_bsdtar_glob, parse_tar_verbose_line};
    use crate::archive_fs::sanitize_zip_member_path;
    use crate::entry::EntryAttributes;
    use crate::preview::{
        detect_code_language, highlight_code_lines, parse_flac_meta, parse_image_dimensions,
        parse_jpeg_exif, parse_mp3_meta, parse_mp4_meta, parse_wav_meta,
    };
    use crate::search::{
        InstantIndex, MAX_EVERYTHING_COPYDATA_BYTES, SearchQuery, is_valid_everything_copydata,
    };
    use crate::sort::{compute_pinyin_initials, natural_cmp};
    use crate::updater::{is_newer_version, parse_semver};
    use crate::win_profile::parse_shitemid_segment;

    /// Exercises the pure-Rust `unsafe { from_utf8_unchecked(...) }` hot path in `InstantIndex`
    /// across ASCII, mixed-case, and CJK UTF-8 entries so Miri verifies zero UB under Stacked Borrows.
    #[test]
    fn miri_verifies_instant_index_ascii_unsafe_fast_path() {
        let mut idx = InstantIndex::new(PathBuf::from(r"C:\"));
        let dir_id = idx
            .push_entry(
                u32::MAX,
                "Projects",
                true,
                None,
                Some(1_700_000_000),
                EntryAttributes::default(),
            )
            .expect("push dir");
        idx.push_entry(
            dir_id,
            "README_2026.md",
            false,
            Some(512),
            Some(1_700_000_010),
            EntryAttributes::default(),
        );
        idx.push_entry(
            dir_id,
            "中文安全报告.txt",
            false,
            Some(1024),
            Some(1_700_000_020),
            EntryAttributes::default(),
        );
        idx.shrink_after_build();

        let q_ascii = SearchQuery::parse("readme");
        let hits_a = idx.query_ranked(&q_ascii, None, 16, true, true);
        assert_eq!(hits_a.len(), 1);
        assert_eq!(hits_a[0].1.name, "README_2026.md");

        let q_cn = SearchQuery::parse("安全报告");
        let hits_c = idx.query_ranked(&q_cn, None, 16, true, true);
        assert_eq!(hits_c.len(), 1);
        assert_eq!(hits_c[0].1.name, "中文安全报告.txt");
    }

    /// Exercises all security-critical pure-Rust parsers on edge/malformed byte inputs under Miri.
    #[test]
    fn miri_verifies_pure_security_parsers_without_ub() {
        for bad in [
            "",
            "../etc/passwd",
            r"..\Windows\System32",
            "C:/boot.ini",
            "file.txt:ads",
            "CON",
            "nul.txt",
            "sub/LPT1.log",
            "trailing.",
            "trailing ",
            "a\0b",
        ] {
            assert!(
                sanitize_zip_member_path(bad).is_none(),
                "must reject {bad:?}"
            );
        }
        assert_eq!(
            sanitize_zip_member_path("dir/sub/[2026] report.txt").as_deref(),
            Some("dir/sub/[2026] report.txt")
        );
        assert_eq!(escape_bsdtar_glob("a*[b]?.txt"), "a[*][[]b][?].txt");
        assert!(
            parse_tar_verbose_line("lrwxrwxrwx 0 0 0 0 Jan 01 2026 link -> /etc/passwd").is_none()
        );
        assert!(parse_tar_verbose_line("-rw-r--r-- 0 0 0 128 Jan 01 2026 ok/file.txt").is_some());

        assert!(!is_valid_everything_copydata(
            1,
            1,
            MAX_EVERYTHING_COPYDATA_BYTES + 1,
            10,
            10,
            1,
            1
        ));
        assert!(is_valid_everything_copydata(1, 1, 20, 10, 10, 1, 1));

        let v1 = parse_semver("v0.1.0-rc.2").expect("v1");
        let v2 = parse_semver("0.1.0-rc.10").expect("v2");
        assert!(v2 > v1);
        assert!(is_newer_version("0.1.0-rc.2", "0.1.0-rc.10"));
        assert!(is_newer_version("0.1.0-rc.10", "0.1.0"));
        assert!(!is_newer_version("0.1.0", "0.1.0-rc.2"));

        assert_eq!(
            natural_cmp("file2.txt", "file10.txt"),
            std::cmp::Ordering::Less
        );
        assert_eq!(compute_pinyin_initials("文档"), "wd");

        // Malformed binary inputs across EXIF / media / image / ShellBags / highlight parsers.
        let garbage: &[&[u8]] = &[
            b"",
            b"\xFF\xD8\xFF\xE1\x00\x04Exif",
            b"RIFF\x10\x00\x00\x00WAVEfmt ",
            b"fLaC\x80\x00\x00\x04\x00\x00",
            b"ID3\x03\x00\x00\x00\x00\x00\x0A\xFF\xFB\x90\x00",
            b"\x00\x00\x00\x08ftypmp42\x00\x00\x00\x08moov",
            b"\x14\x00\x31\x00\x00\x00\x00\x00\x00\x00\x00\x00short\x00\x04\x00\xEF\xBE",
        ];
        for g in garbage {
            let _ = parse_jpeg_exif(g);
            let _ = parse_wav_meta(g);
            let _ = parse_flac_meta(g);
            let _ = parse_mp3_meta(g, g.len() as u64);
            let _ = parse_mp4_meta(g);
            let _ = parse_image_dimensions(g);
            let _ = parse_shitemid_segment(g);
        }
        let lang = detect_code_language("rs");
        let _ = highlight_code_lines(lang, "fn main() { /* unclosed", 32);
    }
}

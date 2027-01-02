//! Pure-Rust security parser fuzz targets driven natively by LibAFL on Windows MSVC & Linux.
//!
//! Covers 4 high-risk untrusted input surfaces:
//! 1. Path normalization, archive member sanitization, `bsdtar` glob escaping & natural/pinyin sort
//! 2. Search query parsing (Everything syntax + regex + size/date filters) & `WM_COPYDATA` checks
//! 3. Theme skin JSON deserialization, ShellBags `SHITEMID` binary parsing & SemVer/Release JSON
//! 4. Preview decoders (JPEG EXIF, WAV/FLAC/MP3/MP4, image dimensions, syntax highlight) & index

use std::path::{Path, PathBuf};

use rs_explorer_core::archive_fs::libarchive::{escape_bsdtar_glob, parse_tar_verbose_line};
use rs_explorer_core::archive_fs::sanitize_zip_member_path;
use rs_explorer_core::entry::{EntryAttributes, FileEntry, FileKind};
use rs_explorer_core::preview::{
    detect_code_language, highlight_code_lines, parse_flac_meta, parse_image_dimensions,
    parse_jpeg_exif, parse_mp3_meta, parse_mp4_meta, parse_wav_meta,
};
use rs_explorer_core::search::{InstantIndex, SearchQuery, is_valid_everything_copydata};
use rs_explorer_core::skin::ThemeSkin;
use rs_explorer_core::sort::{compute_pinyin_initials, natural_cmp};
use rs_explorer_core::updater::{is_newer_version, parse_github_release_json, parse_semver};
use rs_explorer_core::win_profile::parse_shitemid_segment;
use rs_explorer_view::{normalize_user_input, parse_breadcrumbs};

/// Fixed software branch-coverage map fed into LibAFL's `StdMapObserver` + `MaxMapFeedback`.
pub const COVERAGE_MAP_SIZE: usize = 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FuzzTarget {
    All,
    Path,
    Query,
    SkinShellbags,
    PreviewArchive,
}

impl FuzzTarget {
    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw.to_ascii_lowercase().as_str() {
            "all" => Ok(Self::All),
            "path" => Ok(Self::Path),
            "query" => Ok(Self::Query),
            "skin_shellbags" | "skin" | "shellbags" => Ok(Self::SkinShellbags),
            "preview_archive" | "preview" | "archive" => Ok(Self::PreviewArchive),
            other => Err(format!(
                "Unknown fuzz target `{other}` (expected all|path|query|skin_shellbags|preview_archive)"
            )),
        }
    }
}

#[inline]
fn record_edge(map: &mut [u8], base: usize, val: usize) {
    let idx = (base + val) % map.len();
    map[idx] = map[idx].saturating_add(1);
}

/// Dispatch a raw mutated byte slice to the selected target(s), recording outcome coverage signals.
pub fn run_target(target: FuzzTarget, bytes: &[u8], map: &mut [u8]) {
    // Cap input slice at 16 KiB per iteration so LibAFL maintains high exec/s on Windows.
    let bounded = if bytes.len() > 16 * 1024 {
        &bytes[..16 * 1024]
    } else {
        bytes
    };
    match target {
        FuzzTarget::All => {
            fuzz_path_and_archive_sanitize(bounded, map);
            fuzz_search_query_and_match(bounded, map);
            fuzz_skin_and_shellbags(bounded, map);
            fuzz_preview_and_archives(bounded, map);
        }
        FuzzTarget::Path => fuzz_path_and_archive_sanitize(bounded, map),
        FuzzTarget::Query => fuzz_search_query_and_match(bounded, map),
        FuzzTarget::SkinShellbags => fuzz_skin_and_shellbags(bounded, map),
        FuzzTarget::PreviewArchive => fuzz_preview_and_archives(bounded, map),
    }
}

pub fn fuzz_path_and_archive_sanitize(bytes: &[u8], map: &mut [u8]) {
    let text = String::from_utf8_lossy(bytes);
    if let Some(clean) = sanitize_zip_member_path(&text) {
        // Hard security invariant: accepted archive member paths must NEVER violate path safety.
        assert!(!clean.is_empty());
        assert!(!clean.starts_with('/'));
        assert!(!clean.starts_with('\\'));
        assert!(!clean.contains(':'));
        assert!(!clean.contains('\0'));
        for seg in clean.split('/') {
            assert!(seg != ".." && seg != "." && !seg.is_empty());
            assert!(!seg.ends_with('.') && !seg.ends_with(' '));
        }
        record_edge(map, 0, clean.len().min(63));
    } else {
        record_edge(map, 64, bytes.len() % 32);
    }

    let escaped = escape_bsdtar_glob(&text);
    assert!(escaped.len() <= text.len().saturating_mul(3) + 3);
    record_edge(map, 96, usize::from(escaped != text));

    if let Some(parsed) = parse_tar_verbose_line(&text) {
        for seg in parsed.path.split('/') {
            assert!(seg != ".." && seg != "." && !seg.is_empty());
        }
        record_edge(map, 112, usize::from(parsed.is_dir));
    }

    let crumbs = parse_breadcrumbs(Path::new(text.as_ref()));
    record_edge(map, 128, crumbs.len().min(31));

    let norm = normalize_user_input(&text, Path::new(r"C:\Users\Contoso"));
    record_edge(map, 160, usize::from(norm.is_absolute()));

    let mid = text.len() / 2;
    let split = text.floor_char_boundary(mid);
    let (lhs, rhs) = text.split_at(split);
    let ord = natural_cmp(lhs, rhs);
    record_edge(map, 176, (ord as i8 + 1) as usize);

    let py = compute_pinyin_initials(lhs);
    record_edge(map, 192, py.len().min(31));
}

pub fn fuzz_search_query_and_match(bytes: &[u8], map: &mut [u8]) {
    let text = String::from_utf8_lossy(bytes);
    let q = SearchQuery::parse(&text);
    record_edge(map, 256, usize::from(q.is_empty()));

    let sample_entry = FileEntry::new(
        "Report_中文_2026.rs".to_string(),
        PathBuf::from(r"D:\Workspace\Report_中文_2026.rs"),
        FileKind::File,
        Some(4096),
        Some(1_700_000_000),
        EntryAttributes::default(),
    );
    let matched = q.matches_entry(&sample_entry);
    record_edge(map, 272, usize::from(matched));

    if bytes.len() >= 24 {
        let dw = u32::from_le_bytes(bytes[0..4].try_into().unwrap_or([0; 4])) as usize;
        let exp_id = u32::from_le_bytes(bytes[4..8].try_into().unwrap_or([0; 4])) as usize;
        let cb = u32::from_le_bytes(bytes[8..12].try_into().unwrap_or([0; 4]));
        let sh = u32::from_le_bytes(bytes[12..16].try_into().unwrap_or([0; 4])) as usize;
        let eh = u32::from_le_bytes(bytes[16..20].try_into().unwrap_or([0; 4])) as usize;
        let sp = u32::from_le_bytes(bytes[20..24].try_into().unwrap_or([0; 4]));
        let ok = is_valid_everything_copydata(dw, exp_id, cb, sh, eh, sp, sp);
        if ok {
            assert!(cb >= 20 && cb <= rs_explorer_core::search::MAX_EVERYTHING_COPYDATA_BYTES);
            assert!(eh != 0 && dw == exp_id);
        }
        record_edge(map, 288, usize::from(ok));
    }
}

pub fn fuzz_skin_and_shellbags(bytes: &[u8], map: &mut [u8]) {
    if let Ok(skin) = serde_json::from_slice::<ThemeSkin>(bytes) {
        record_edge(map, 384, skin.name.len().min(31));
    } else {
        record_edge(map, 416, bytes.len() % 16);
    }

    if let Some(seg) = parse_shitemid_segment(bytes) {
        record_edge(map, 448, match seg {
            rs_explorer_core::win_profile::ShItemSegment::RootContainer => 1,
            rs_explorer_core::win_profile::ShItemSegment::Drive(_) => 2,
            rs_explorer_core::win_profile::ShItemSegment::Name(_) => 3,
        });
    }

    let text = String::from_utf8_lossy(bytes);
    if let Some(sv) = parse_semver(&text) {
        assert!(!is_newer_version(&sv.to_string(), &sv.to_string()));
        record_edge(map, 464, (sv.major % 16) as usize);
    }

    if let Ok(rel) = parse_github_release_json(&text) {
        assert!(
            rel.html_url
                .starts_with(rs_explorer_core::updater::ALLOWED_RELEASE_URL_PREFIX)
        );
        record_edge(map, 496, 1);
    }
}

pub fn fuzz_preview_and_archives(bytes: &[u8], map: &mut [u8]) {
    if parse_jpeg_exif(bytes).is_some() {
        record_edge(map, 512, 1);
    }
    if parse_wav_meta(bytes).is_some() {
        record_edge(map, 520, 1);
    }
    if parse_flac_meta(bytes).is_some() {
        record_edge(map, 528, 1);
    }
    if parse_mp3_meta(bytes, bytes.len() as u64).is_some() {
        record_edge(map, 536, 1);
    }
    if parse_mp4_meta(bytes).is_some() {
        record_edge(map, 544, 1);
    }
    if parse_image_dimensions(bytes).is_some() {
        record_edge(map, 552, 1);
    }

    let text = String::from_utf8_lossy(bytes);
    let lang = detect_code_language("rs");
    let spans = highlight_code_lines(lang, &text, 16);
    record_edge(map, 576, spans.len().min(31));

    // Exercise InstantIndex ASCII/UTF-8 insertion & ranked query safety under fuzzing.
    let mut idx = InstantIndex::new(PathBuf::from(r"C:\"));
    for seg in text.split('\n').take(8) {
        let trimmed = seg.trim();
        if !trimmed.is_empty() && trimmed.len() <= 255 {
            let _ = idx.push_entry(
                u32::MAX,
                trimmed,
                false,
                Some(bytes.len() as u64),
                None,
                EntryAttributes::default(),
            );
        }
    }
    let q = SearchQuery::parse("a");
    let hits = idx.query_ranked(&q, None, 8, true, true);
    record_edge(map, 640, hits.len().min(15));
}

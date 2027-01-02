use std::collections::HashMap;

use crate::config::{FolderViewPref, ViewMode};

/// Hard upper bound on imported ShellBags entries (aligned with `AppConfig::folder_views` cap).
pub const MAX_SHELLBAG_ENTRIES: usize = 128;

/// Maximum `BagMRU` tree recursion depth to prevent stack exhaustion or cyclic loops.
pub const MAX_SHELLBAG_DEPTH: usize = 16;

/// Windows `0xBEEF0004` file/folder entry extension block signature (little-endian).
const BEEF0004_SIGNATURE: u32 = 0xBEEF_0004;

/// Binary GUID for "This PC" / "My Computer" (`{20D04FE0-3AEA-1069-A2D8-08002B30309D}`).
const THIS_PC_GUID_BYTES: [u8; 16] = [
    0xE0, 0x4F, 0xD0, 0x20, 0xEA, 0x3A, 0x69, 0x10, 0xA2, 0xD8, 0x08, 0x00, 0x2B, 0x30, 0x30, 0x9D,
];

/// Decoded path segment extracted from a single Windows `SHITEMID` binary record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShItemSegment {
    /// Transparent namespace container root (e.g. This PC `{20D04FE0-3AEA-1069-A2D8-08002B30309D}`).
    RootContainer,
    /// Drive volume root (`0x2F`), normalized as uppercase `X:\`.
    Drive(String),
    /// File or directory segment (`0x31`/`0x32`/`0x35`/`0x36`), preferring the `0xBEEF0004`
    /// UTF-16LE long name over the legacy ASCII 8.3 short name.
    Name(String),
}

/// Strictly bounds-checked pure parser for a single Windows `SHITEMID` record.
///
/// Accepts either a single `SHITEMID` slice or a full `ITEMIDLIST` buffer starting with the
/// 2-byte little-endian `cb` length prefix. Returns `None` on truncated, zero-length, unsupported,
/// or unsafe payloads without ever panicking or looping.
#[must_use]
pub fn parse_shitemid_segment(bytes: &[u8]) -> Option<ShItemSegment> {
    if bytes.len() < 3 {
        return None;
    }
    let cb = usize::from(u16::from_le_bytes([bytes[0], bytes[1]]));
    if cb < 3 || cb > bytes.len() {
        return None;
    }
    let item = &bytes[..cb];
    let item_type = item[2];

    if item_type == 0x1F {
        if item.len() >= 20 && item[4..20] == THIS_PC_GUID_BYTES {
            return Some(ShItemSegment::RootContainer);
        }
        return None;
    }

    if item_type == 0x2F || (item_type & 0x70) == 0x20 {
        return parse_drive_item(item);
    }

    if matches!(item_type, 0x31 | 0x32 | 0x35 | 0x36) || (item_type & 0x70) == 0x30 {
        return parse_fs_entry_item(item, item_type);
    }

    None
}

fn parse_drive_item(item: &[u8]) -> Option<ShItemSegment> {
    if item.len() < 5 {
        return None;
    }
    let letter = item[3];
    if !letter.is_ascii_alphabetic() || item[4] != b':' {
        return None;
    }
    if item.len() > 5 && !matches!(item[5], b'\\' | 0) {
        return None;
    }
    Some(ShItemSegment::Drive(format!(
        "{}:\\",
        (letter as char).to_ascii_uppercase()
    )))
}

fn parse_fs_entry_item(item: &[u8], item_type: u8) -> Option<ShItemSegment> {
    // Standard File/Folder SHITEMID header is 14 bytes:
    // [0..2] cb, [2] type, [3] pad, [4..8] size, [8..10] dos_date, [10..12] dos_time, [12..14] attrs.
    const HEADER_LEN: usize = 14;
    if item.len() <= HEADER_LEN {
        return None;
    }

    let is_unicode_primary = (item_type & 0x04) != 0;
    let (primary_name, after_primary) = if is_unicode_primary {
        read_utf16le_nul(&item[HEADER_LEN..])
            .map(|(s, consumed)| (Some(s), HEADER_LEN + consumed))
            .unwrap_or((None, item.len()))
    } else {
        let rest = &item[HEADER_LEN..];
        let nul_rel = rest.iter().position(|&b| b == 0);
        let (raw_bytes, raw_end) = match nul_rel {
            Some(pos) => (&rest[..pos], HEADER_LEN + pos + 1),
            None => (rest, item.len()),
        };
        let aligned = if raw_end % 2 == 1 && raw_end < item.len() {
            raw_end + 1
        } else {
            raw_end
        };
        let decoded = decode_ascii_short_name(raw_bytes);
        (decoded, aligned)
    };

    let long_name = find_beef0004_long_name(item, after_primary);

    let chosen = long_name
        .filter(|s| is_safe_segment_name(s))
        .or_else(|| primary_name.filter(|s| is_safe_segment_name(s)))?;
    Some(ShItemSegment::Name(chosen))
}

fn decode_ascii_short_name(raw: &[u8]) -> Option<String> {
    if raw.is_empty() {
        return None;
    }
    let s = String::from_utf8_lossy(raw).into_owned();
    (!s.is_empty()).then_some(s)
}

fn find_beef0004_long_name(item: &[u8], start_hint: usize) -> Option<String> {
    if let Some(name) = scan_extension_blocks(item, start_hint) {
        return Some(name);
    }

    // Vista/Win7/Win10/Win11 also store the 2-byte offset of the first extension block at the
    // very end of the SHITEMID; try that offset if it differs from `start_hint`.
    if item.len() >= 10 {
        let tail_off = usize::from(u16::from_le_bytes([
            item[item.len() - 2],
            item[item.len() - 1],
        ]));
        if tail_off >= 14 && tail_off != start_hint && tail_off + 8 <= item.len() {
            return scan_extension_blocks(item, tail_off);
        }
    }

    None
}

fn scan_extension_blocks(item: &[u8], start: usize) -> Option<String> {
    let mut pos = start;
    // Cap extension block iterations so adversarial data cannot cause excessive work.
    for _ in 0..8 {
        if pos + 8 > item.len() {
            break;
        }
        let ext_size = usize::from(u16::from_le_bytes([item[pos], item[pos + 1]]));
        if ext_size < 8 || pos.checked_add(ext_size).is_none_or(|end| end > item.len()) {
            break;
        }
        let ext_ver = u16::from_le_bytes([item[pos + 2], item[pos + 3]]);
        let ext_sig =
            u32::from_le_bytes([item[pos + 4], item[pos + 5], item[pos + 6], item[pos + 7]]);
        if ext_sig == BEEF0004_SIGNATURE
            && let Some(name) = parse_beef0004_block(&item[pos..pos + ext_size], ext_ver)
        {
            return Some(name);
        }
        pos += ext_size;
    }
    None
}

fn parse_beef0004_block(block: &[u8], ext_ver: u16) -> Option<String> {
    // Documented `0xBEEF0004` UTF-16LE long-name payload offsets by Windows Shell version:
    // v3 (XP) = 20, v7 (Vista) = 38, v8 (Win7) = 42, v9+ (Win8/10/11) = 46.
    let name_offset = match ext_ver {
        3 => 20usize,
        7 => 38usize,
        8 => 42usize,
        v if v >= 9 => 46usize,
        _ => return None,
    };

    // Exclude the trailing 2-byte `version_offset` field at the end of the extension block.
    let payload_end = block.len().checked_sub(2)?;
    if name_offset >= payload_end {
        return None;
    }

    let (name, _) = read_utf16le_nul(&block[name_offset..payload_end])?;
    (!name.is_empty()).then_some(name)
}

fn read_utf16le_nul(bytes: &[u8]) -> Option<(String, usize)> {
    let mut units = Vec::new();
    let mut i = 0usize;
    while i + 1 < bytes.len() {
        let code = u16::from_le_bytes([bytes[i], bytes[i + 1]]);
        i += 2;
        if code == 0 {
            return Some((String::from_utf16_lossy(&units), i));
        }
        units.push(code);
        if units.len() >= 512 {
            break;
        }
    }
    if units.is_empty() {
        None
    } else {
        Some((String::from_utf16_lossy(&units), i))
    }
}

fn is_safe_segment_name(name: &str) -> bool {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed == "." || trimmed == ".." || trimmed.len() > 260 {
        return false;
    }
    !trimmed
        .chars()
        .any(|c| matches!(c, '\\' | '/' | '\0') || c.is_control())
}

/// Map native Windows ShellBag view values (`LogicalViewMode`, `Mode`, `IconSize`, `FFlags`)
/// into `rs-explorer`'s [`ViewMode`].
#[must_use]
pub fn decode_bag_view_mode(
    logical_view_mode: Option<u32>,
    mode: Option<u32>,
    icon_size: Option<u32>,
    _fflags: Option<u32>,
) -> ViewMode {
    // Only return early on recognized `FOLDERLOGICALVIEWMODE` values (1..=5);
    // `FLVM_UNSPECIFIED` (0xFFFFFFFF / -1) and unknown values fall through to `Mode`.
    if let Some(lvm) = logical_view_mode {
        match lvm {
            1 => return ViewMode::Details,
            2 => return ViewMode::Tiles,
            3 => return icon_mode_from_size(icon_size),
            4 => return ViewMode::List,
            5 => return ViewMode::Content,
            _ => {}
        }
    }

    if let Some(m) = mode {
        return match m {
            1 => icon_mode_from_size(icon_size),
            2 => ViewMode::SmallIcons,
            3 => ViewMode::List,
            4 => ViewMode::Details,
            5 => {
                if icon_size.is_some_and(|sz| sz >= 128) {
                    ViewMode::ExtraLargeIcons
                } else {
                    ViewMode::LargeIcons
                }
            }
            6 => ViewMode::Tiles,
            7 => ViewMode::LargeIcons,
            8 => ViewMode::Content,
            _ => ViewMode::Details,
        };
    }

    ViewMode::Details
}

fn icon_mode_from_size(icon_size: Option<u32>) -> ViewMode {
    match icon_size {
        Some(sz) if sz >= 128 => ViewMode::ExtraLargeIcons,
        Some(sz) if sz >= 64 => ViewMode::LargeIcons,
        Some(sz) if sz >= 32 => ViewMode::MediumIcons,
        Some(_) => ViewMode::SmallIcons,
        None => ViewMode::MediumIcons,
    }
}

/// Strictly read-only importer for Windows Explorer per-folder view preferences stored under
/// `HKCU\Software\Classes\Local Settings\Software\Microsoft\Windows\Shell\BagMRU` and
/// `Bags\<NodeSlot>\Shell`.
///
/// Never modifies the Windows Registry. Enforces hard depth (`<= 16`), entry (`<= 128`), and
/// traversal bounds so malformed or huge registry trees return quickly and safely.
#[must_use]
pub fn import_windows_shellbags(max_entries: usize) -> HashMap<String, FolderViewPref> {
    let cap = max_entries.min(MAX_SHELLBAG_ENTRIES);
    if cap == 0 {
        return HashMap::new();
    }

    #[cfg(windows)]
    {
        super::shellbags_reg::import_windows_shellbags_impl(cap)
    }

    #[cfg(not(windows))]
    {
        HashMap::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_drive_shitemid(letter: u8) -> Vec<u8> {
        let mut buf = vec![0u8; 25];
        buf[0..2].copy_from_slice(&(25u16).to_le_bytes());
        buf[2] = 0x2F;
        buf[3] = letter;
        buf[4] = b':';
        buf[5] = b'\\';
        buf
    }

    fn build_dir_shitemid_with_beef0004(
        short_name: &str,
        long_name: &str,
        ext_ver: u16,
    ) -> Vec<u8> {
        let mut item = Vec::new();
        item.extend_from_slice(&0u16.to_le_bytes());
        item.push(0x31);
        item.push(0x00);
        item.extend_from_slice(&0u32.to_le_bytes());
        item.extend_from_slice(&0u16.to_le_bytes());
        item.extend_from_slice(&0u16.to_le_bytes());
        item.extend_from_slice(&0x0010u16.to_le_bytes());
        item.extend_from_slice(short_name.as_bytes());
        item.push(0);
        if item.len() % 2 == 1 {
            item.push(0);
        }

        let ext_offset = item.len() as u16;
        let name_off = match ext_ver {
            3 => 20usize,
            7 => 38usize,
            8 => 42usize,
            _ => 46usize,
        };
        let mut ext = vec![0u8; name_off];
        ext[2..4].copy_from_slice(&ext_ver.to_le_bytes());
        ext[4..8].copy_from_slice(&BEEF0004_SIGNATURE.to_le_bytes());
        for u in long_name.encode_utf16().chain(Some(0u16)) {
            ext.extend_from_slice(&u.to_le_bytes());
        }
        ext.extend_from_slice(&ext_offset.to_le_bytes());
        let ext_len = ext.len() as u16;
        ext[0..2].copy_from_slice(&ext_len.to_le_bytes());

        item.extend_from_slice(&ext);
        let cb = item.len() as u16;
        item[0..2].copy_from_slice(&cb.to_le_bytes());
        item
    }

    #[test]
    fn parses_drive_root_and_this_pc_container() {
        let drive = build_drive_shitemid(b'd');
        assert_eq!(
            parse_shitemid_segment(&drive),
            Some(ShItemSegment::Drive("D:\\".to_string()))
        );

        let mut this_pc = vec![0u8; 20];
        this_pc[0..2].copy_from_slice(&(20u16).to_le_bytes());
        this_pc[2] = 0x1F;
        this_pc[3] = 0x50;
        this_pc[4..20].copy_from_slice(&THIS_PC_GUID_BYTES);
        assert_eq!(
            parse_shitemid_segment(&this_pc),
            Some(ShItemSegment::RootContainer)
        );
    }

    #[test]
    fn parses_beef0004_unicode_folder_names_across_windows_versions() {
        for ver in [3u16, 7, 8, 9] {
            let blob = build_dir_shitemid_with_beef0004("CONTOS~1", "Contoso 项目资料 (2026)", ver);
            assert_eq!(
                parse_shitemid_segment(&blob),
                Some(ShItemSegment::Name("Contoso 项目资料 (2026)".to_string())),
                "failed for 0xBEEF0004 version {ver}"
            );
        }

        // Plain 0x32 file entry with ASCII short name only (no extension block).
        let mut ascii_only = vec![0u8; 14];
        ascii_only[2] = 0x32;
        ascii_only.extend_from_slice(b"archive.zip\0");
        let cb = ascii_only.len() as u16;
        ascii_only[0..2].copy_from_slice(&cb.to_le_bytes());
        assert_eq!(
            parse_shitemid_segment(&ascii_only),
            Some(ShItemSegment::Name("archive.zip".to_string()))
        );
    }

    #[test]
    fn rejects_truncated_corrupt_and_traversal_shitemids_without_panicking() {
        assert_eq!(parse_shitemid_segment(&[]), None);
        assert_eq!(parse_shitemid_segment(&[0, 0]), None);
        assert_eq!(parse_shitemid_segment(&[0, 0, 0x31]), None);
        assert_eq!(parse_shitemid_segment(&[0xFF, 0xFF, 0x31, 0x00]), None);
        assert_eq!(parse_shitemid_segment(&[4, 0, 0x2F, b'1']), None);

        // Adversarial zero-size extension block must never loop infinitely.
        let mut bad_ext = vec![0u8; 32];
        bad_ext[0..2].copy_from_slice(&(32u16).to_le_bytes());
        bad_ext[2] = 0x31;
        bad_ext[14..18].copy_from_slice(b"OK\0\0");
        assert_eq!(
            parse_shitemid_segment(&bad_ext),
            Some(ShItemSegment::Name("OK".to_string()))
        );

        // Path traversal segment `..` or embedded backslash must be rejected.
        let traversal = build_dir_shitemid_with_beef0004("..", "..\\evil", 9);
        assert_eq!(parse_shitemid_segment(&traversal), None);
    }

    #[test]
    fn decodes_windows_shellbag_view_modes_accurately() {
        assert_eq!(
            decode_bag_view_mode(Some(1), None, Some(16), None),
            ViewMode::Details
        );
        assert_eq!(
            decode_bag_view_mode(Some(2), None, None, None),
            ViewMode::Tiles
        );
        assert_eq!(
            decode_bag_view_mode(Some(3), None, Some(256), None),
            ViewMode::ExtraLargeIcons
        );
        assert_eq!(
            decode_bag_view_mode(Some(3), None, Some(96), None),
            ViewMode::LargeIcons
        );
        assert_eq!(
            decode_bag_view_mode(Some(3), None, Some(48), None),
            ViewMode::MediumIcons
        );
        assert_eq!(
            decode_bag_view_mode(Some(3), None, Some(16), None),
            ViewMode::SmallIcons
        );
        assert_eq!(
            decode_bag_view_mode(Some(4), None, None, None),
            ViewMode::List
        );
        assert_eq!(
            decode_bag_view_mode(Some(5), None, None, None),
            ViewMode::Content
        );

        assert_eq!(
            decode_bag_view_mode(None, Some(4), None, None),
            ViewMode::Details
        );
        assert_eq!(
            decode_bag_view_mode(None, Some(5), Some(96), None),
            ViewMode::LargeIcons
        );
        assert_eq!(
            decode_bag_view_mode(None, Some(5), Some(256), None),
            ViewMode::ExtraLargeIcons
        );
        // `FFlags & 0x2` is `FWF_ABBREVIATEDNAMES` (not small icons), and `FLVM_UNSPECIFIED`
        // (`0xFFFF_FFFF`) must fall through to `Mode`.
        assert_eq!(
            decode_bag_view_mode(None, None, None, Some(0x0000_0002)),
            ViewMode::Details
        );
        assert_eq!(
            decode_bag_view_mode(Some(0xFFFF_FFFF), Some(3), None, None),
            ViewMode::List
        );
        assert_eq!(
            decode_bag_view_mode(Some(0xFFFF_FFFF), Some(6), None, None),
            ViewMode::Tiles
        );
    }

    #[cfg(windows)]
    #[test]
    fn parses_real_windows_shparsedisplayname_chinese_folder_pidl() {
        use std::ffi::c_void;
        use std::os::windows::ffi::OsStrExt;
        use tempfile::tempdir;
        use windows::Win32::System::Com::CoTaskMemFree;
        use windows::Win32::UI::Shell::Common::ITEMIDLIST;
        use windows::Win32::UI::Shell::SHParseDisplayName;
        use windows::core::PCWSTR;

        let dir = tempdir().expect("tempdir");
        let leaf_name = "Contoso_测试目录_ShellBag";
        let leaf = dir.path().join(leaf_name);
        std::fs::create_dir(&leaf).expect("create test folder");

        let wide: Vec<u16> = leaf.as_os_str().encode_wide().chain(Some(0)).collect();
        let mut pidl: *mut ITEMIDLIST = std::ptr::null_mut();
        // SAFETY: `wide` is NUL-terminated UTF-16; `pidl` is freed immediately below.
        unsafe { SHParseDisplayName(PCWSTR(wide.as_ptr()), None, &mut pidl, 0, None) }
            .expect("SHParseDisplayName");

        let mut segments = Vec::new();
        let mut cur = pidl.cast::<u8>();
        for _ in 0..32 {
            // SAFETY: `cur` walks a valid NUL-terminated `ITEMIDLIST` returned by Windows Shell.
            let cb = usize::from(unsafe { std::ptr::read_unaligned(cur.cast::<u16>()) });
            if cb == 0 {
                break;
            }
            // SAFETY: `cb` bytes belong to this `SHITEMID` within the Shell-allocated PIDL.
            let slice = unsafe { std::slice::from_raw_parts(cur, cb) };
            if let Some(seg) = parse_shitemid_segment(slice) {
                segments.push(seg);
            }
            // SAFETY: Advances to the next `SHITEMID` within the same `ITEMIDLIST` allocation.
            cur = unsafe { cur.add(cb) };
        }
        // SAFETY: Frees Shell-allocated PIDL exactly once.
        unsafe { CoTaskMemFree(Some(pidl.cast::<c_void>())) };

        assert!(segments.contains(&ShItemSegment::Name(leaf_name.to_string())));
    }

    #[test]
    fn imports_live_windows_shellbags_within_cap_safely() {
        let map = import_windows_shellbags(16);
        assert!(map.len() <= 16);
        assert!(import_windows_shellbags(0).is_empty());
    }
}

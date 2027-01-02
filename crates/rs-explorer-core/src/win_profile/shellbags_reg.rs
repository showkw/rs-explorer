//! Read-only Windows Registry traversal for `BagMRU` and `Bags\<NodeSlot>\Shell`.

use std::collections::HashMap;
use std::path::PathBuf;

use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_READ, REG_BINARY, REG_DWORD, REG_SZ, REG_VALUE_TYPE, RegCloseKey,
    RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW,
};
use windows::core::{PCWSTR, PWSTR, w};

use super::shellbags::{
    MAX_SHELLBAG_DEPTH, ShItemSegment, decode_bag_view_mode, parse_shitemid_segment,
};
use crate::config::{AppConfig, FolderViewPref};
use crate::sort::{GroupBy, SortColumn, SortDirection};

const MAX_VISITED_MRU_NODES: usize = 2048;
const MAX_MRU_CHILDREN_PER_KEY: usize = 256;

/// Binary `FMTID_Storage` (`{B725F130-47EF-101A-A5F1-02608C9EEBAC}`) used in Shell `Sort` blobs.
const FMTID_STORAGE_BYTES: [u8; 16] = [
    0x30, 0xF1, 0x25, 0xB7, 0xEF, 0x47, 0x1A, 0x10, 0xA5, 0xF1, 0x02, 0x60, 0x8C, 0x9E, 0xEB, 0xAC,
];

/// Binary `FMTID_ShellDetails` (`{28636AA6-953D-11D2-B5D6-00C04FD918D0}`).
const FMTID_SHELL_DETAILS_BYTES: [u8; 16] = [
    0xA6, 0x6A, 0x63, 0x28, 0x3D, 0x95, 0xD2, 0x11, 0xB5, 0xD6, 0x00, 0xC0, 0x4F, 0xD9, 0x18, 0xD0,
];

pub(super) fn import_windows_shellbags_impl(max_entries: usize) -> HashMap<String, FolderViewPref> {
    let mut root_key = HKEY::default();
    let mru_path = w!(r"Software\Classes\Local Settings\Software\Microsoft\Windows\Shell\BagMRU");
    // SAFETY: Strictly read-only `KEY_READ` open on current user's ShellBags `BagMRU` key.
    if unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            mru_path,
            Some(0),
            KEY_READ,
            &mut root_key,
        )
    }
    .is_err()
    {
        return HashMap::new();
    }
    let root_guard = RegKeyGuard(root_key);

    let mut out = HashMap::new();
    let mut visited = 0usize;
    walk_bag_mru(root_guard.0, None, 0, max_entries, &mut visited, &mut out);
    out
}

fn walk_bag_mru(
    key: HKEY,
    current_path: Option<&PathBuf>,
    depth: usize,
    max_entries: usize,
    visited: &mut usize,
    out: &mut HashMap<String, FolderViewPref>,
) {
    if depth > MAX_SHELLBAG_DEPTH || out.len() >= max_entries || *visited >= MAX_VISITED_MRU_NODES {
        return;
    }
    *visited += 1;

    if let Some(path) = current_path
        && let Some(node_slot) = read_reg_dword(key, "NodeSlot")
        && let Some(pref) = read_bag_folder_view_pref(node_slot)
        && let Some(norm_key) = AppConfig::folder_view_key(path)
    {
        out.entry(norm_key).or_insert(pref);
        if out.len() >= max_entries {
            return;
        }
    }

    if depth == MAX_SHELLBAG_DEPTH {
        return;
    }

    for child_name in enum_numeric_subkeys(key, MAX_MRU_CHILDREN_PER_KEY) {
        if out.len() >= max_entries || *visited >= MAX_VISITED_MRU_NODES {
            break;
        }
        let Some(blob) = read_reg_binary(key, &child_name) else {
            continue;
        };
        let Some(seg) = parse_shitemid_segment(&blob) else {
            continue;
        };

        let is_container = matches!(seg, ShItemSegment::RootContainer);
        let next_path = match seg {
            ShItemSegment::RootContainer => current_path.cloned(),
            ShItemSegment::Drive(drive) => Some(PathBuf::from(drive)),
            ShItemSegment::Name(name) => current_path.map(|base| base.join(name)),
        };

        if next_path.is_none() && !is_container {
            continue;
        }

        let Some(child_key) = open_subkey_readonly(key, &child_name) else {
            continue;
        };
        walk_bag_mru(
            child_key.0,
            next_path.as_ref(),
            depth + 1,
            max_entries,
            visited,
            out,
        );
    }
}

fn read_bag_folder_view_pref(node_slot: u32) -> Option<FolderViewPref> {
    let shell_subkey = format!(
        r"Software\Classes\Local Settings\Software\Microsoft\Windows\Shell\Bags\{node_slot}\Shell"
    );
    let shell_key = open_subkey_readonly(HKEY_CURRENT_USER, &shell_subkey)?;

    // Prefer direct values on `Bags\<NodeSlot>\Shell`; on Windows 10/11 view values often reside
    // one level deeper under a FolderType GUID subkey (`Shell\{5C4F28B5-...}`).
    if let Some(pref) = extract_pref_from_shell_key(shell_key.0) {
        return Some(pref);
    }

    for sub in enum_subkeys(shell_key.0, 8) {
        if sub.starts_with('{')
            && sub.ends_with('}')
            && let Some(guid_key) = open_subkey_readonly(shell_key.0, &sub)
            && let Some(pref) = extract_pref_from_shell_key(guid_key.0)
        {
            return Some(pref);
        }
    }

    None
}

fn extract_pref_from_shell_key(key: HKEY) -> Option<FolderViewPref> {
    let logical_view_mode = read_reg_dword(key, "LogicalViewMode");
    let mode = read_reg_dword(key, "Mode");
    let icon_size = read_reg_dword(key, "IconSize");
    let fflags = read_reg_dword(key, "FFlags");

    if logical_view_mode.is_none() && mode.is_none() && icon_size.is_none() && fflags.is_none() {
        return None;
    }

    let view_mode = decode_bag_view_mode(logical_view_mode, mode, icon_size, fflags);
    let (sort_column, sort_direction) = read_reg_binary(key, "Sort")
        .and_then(|b| decode_sort_blob(&b))
        .unwrap_or((SortColumn::Name, SortDirection::Asc));
    let group_by = decode_group_by_key(key);

    Some(FolderViewPref {
        view_mode,
        sort_column,
        sort_direction,
        group_by,
    })
}

fn decode_sort_blob(blob: &[u8]) -> Option<(SortColumn, SortDirection)> {
    // Windows Explorer `Sort` binary property list: 16-byte header + count(u32) + entries of
    // 24 bytes each: FMTID(16) + PID(4) + direction(i32: 1=Asc, -1=Desc).
    if blob.len() < 44 {
        return None;
    }
    let count = u32::from_le_bytes([blob[16], blob[17], blob[18], blob[19]]);
    if count == 0 {
        return None;
    }
    let fmtid = &blob[20..36];
    let pid = u32::from_le_bytes([blob[36], blob[37], blob[38], blob[39]]);
    let dir_raw = i32::from_le_bytes([blob[40], blob[41], blob[42], blob[43]]);

    let col = if fmtid == FMTID_STORAGE_BYTES {
        match pid {
            4 => SortColumn::Kind,
            10 => SortColumn::Name,
            12 => SortColumn::Size,
            14 => SortColumn::Modified,
            15 => SortColumn::Created,
            _ => return None,
        }
    } else if fmtid == FMTID_SHELL_DETAILS_BYTES && pid == 11 {
        SortColumn::Kind
    } else {
        return None;
    };

    let direction = if dir_raw < 0 {
        SortDirection::Desc
    } else {
        SortDirection::Asc
    };
    Some((col, direction))
}

fn decode_group_by_key(key: HKEY) -> GroupBy {
    let Some(fmtid) = read_reg_string(key, "GroupByKey:FMTID") else {
        return GroupBy::None;
    };
    let Some(pid) = read_reg_dword(key, "GroupByKey:PID") else {
        return GroupBy::None;
    };
    if fmtid.eq_ignore_ascii_case("{B725F130-47EF-101A-A5F1-02608C9EEBAC}") {
        match pid {
            4 => GroupBy::Kind,
            10 => GroupBy::Name,
            12 => GroupBy::Size,
            14 => GroupBy::Modified,
            _ => GroupBy::None,
        }
    } else if fmtid.eq_ignore_ascii_case("{28636AA6-953D-11D2-B5D6-00C04FD918D0}") && pid == 11 {
        GroupBy::Kind
    } else {
        GroupBy::None
    }
}

struct RegKeyGuard(HKEY);

impl Drop for RegKeyGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: Valid registry key handle opened via `RegOpenKeyExW`.
            let _ = unsafe { RegCloseKey(self.0) };
        }
    }
}

fn to_wide_nul(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

fn open_subkey_readonly(parent: HKEY, subkey: &str) -> Option<RegKeyGuard> {
    let wide = to_wide_nul(subkey);
    let mut out = HKEY::default();
    // SAFETY: Strictly read-only `KEY_READ` open with NUL-terminated UTF-16 subkey path.
    if unsafe { RegOpenKeyExW(parent, PCWSTR(wide.as_ptr()), Some(0), KEY_READ, &mut out) }.is_err()
    {
        return None;
    }
    Some(RegKeyGuard(out))
}

fn enum_numeric_subkeys(key: HKEY, limit: usize) -> Vec<String> {
    enum_subkeys(key, limit)
        .into_iter()
        .filter(|name| !name.is_empty() && name.bytes().all(|b| b.is_ascii_digit()))
        .collect()
}

fn enum_subkeys(key: HKEY, limit: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut buf = vec![0u16; 256];
    for idx in 0..limit {
        let mut len = buf.len() as u32;
        // SAFETY: `buf` is valid writable UTF-16 storage of length `len`.
        let status = unsafe {
            RegEnumKeyExW(
                key,
                idx as u32,
                Some(PWSTR(buf.as_mut_ptr())),
                &mut len,
                None,
                None,
                None,
                None,
            )
        };
        if status.is_err() {
            break;
        }
        out.push(String::from_utf16_lossy(&buf[..len as usize]));
    }
    out
}

fn read_reg_dword(key: HKEY, name: &str) -> Option<u32> {
    let wide = to_wide_nul(name);
    let mut kind = REG_VALUE_TYPE::default();
    let mut val = 0u32;
    let mut len = std::mem::size_of::<u32>() as u32;
    // SAFETY: `val` is 4-byte aligned stack storage matching `len`.
    let status = unsafe {
        RegQueryValueExW(
            key,
            PCWSTR(wide.as_ptr()),
            None,
            Some(&mut kind),
            Some((&mut val as *mut u32).cast::<u8>()),
            Some(&mut len),
        )
    };
    (status.is_ok() && kind == REG_DWORD && len == 4).then_some(val)
}

fn read_reg_binary(key: HKEY, name: &str) -> Option<Vec<u8>> {
    const MAX_BLOB_BYTES: usize = 16 * 1024;
    let wide = to_wide_nul(name);
    let mut kind = REG_VALUE_TYPE::default();
    let mut len = 0u32;
    // SAFETY: First query retrieves required byte length without writing payload.
    let status = unsafe {
        RegQueryValueExW(
            key,
            PCWSTR(wide.as_ptr()),
            None,
            Some(&mut kind),
            None,
            Some(&mut len),
        )
    };
    if status.is_err() || kind != REG_BINARY || len == 0 || (len as usize) > MAX_BLOB_BYTES {
        return None;
    }

    let mut buf = vec![0u8; len as usize];
    // SAFETY: `buf` holds `len` writable bytes for `RegQueryValueExW`.
    let status = unsafe {
        RegQueryValueExW(
            key,
            PCWSTR(wide.as_ptr()),
            None,
            Some(&mut kind),
            Some(buf.as_mut_ptr()),
            Some(&mut len),
        )
    };
    if status.is_err() || kind != REG_BINARY {
        return None;
    }
    buf.truncate(len as usize);
    Some(buf)
}

fn read_reg_string(key: HKEY, name: &str) -> Option<String> {
    let wide = to_wide_nul(name);
    let mut kind = REG_VALUE_TYPE::default();
    let mut len = 0u32;
    // SAFETY: Query byte length of registry string value.
    let status = unsafe {
        RegQueryValueExW(
            key,
            PCWSTR(wide.as_ptr()),
            None,
            Some(&mut kind),
            None,
            Some(&mut len),
        )
    };
    if status.is_err() || kind != REG_SZ || !(2..=1024).contains(&len) {
        return None;
    }
    let mut buf = vec![0u16; (len as usize).div_ceil(2)];
    // SAFETY: `buf` is valid writable UTF-16 buffer of at least `len` bytes.
    let status = unsafe {
        RegQueryValueExW(
            key,
            PCWSTR(wide.as_ptr()),
            None,
            Some(&mut kind),
            Some(buf.as_mut_ptr().cast::<u8>()),
            Some(&mut len),
        )
    };
    if status.is_err() || kind != REG_SZ {
        return None;
    }
    let units = (len as usize) / 2;
    let slice = &buf[..units.min(buf.len())];
    let end = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
    Some(String::from_utf16_lossy(&slice[..end]))
}

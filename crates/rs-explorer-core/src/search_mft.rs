use std::collections::HashMap;
use std::fmt;
use std::path::PathBuf;

use crate::entry::{EntryAttributes, FileEntry, FileKind};
use crate::search::SearchQuery;
use crate::sort::compute_pinyin_initials;

/// Structured NTFS `$MFT` / USN Journal error preserving raw Win32 error codes for reliable
/// access-denied vs unsupported-volume classification without text substring matching.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MftError {
    pub win32_code: Option<u32>,
    pub message: String,
}

impl MftError {
    #[must_use]
    pub fn is_access_denied(&self) -> bool {
        self.win32_code == Some(5)
    }
}

impl fmt::Display for MftError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for MftError {}

/// Compact Everything-style flat MFT index node (never pre-allocates full path strings).
#[derive(Debug, Clone)]
pub struct MftNode {
    pub frn: u64,
    pub parent_frn: u64,
    pub name: String,
    pub name_lower: String,
    pub pinyin_initials: String,
    pub is_dir: bool,
    pub attributes: EntryAttributes,
    pub alive: bool,
}

/// In-memory NTFS `$MFT` volume index modeled after Everything's FRN parent-chain architecture,
/// tracking `(journal_id, next_usn)` so subsequent searches stay fresh via `FSCTL_READ_USN_JOURNAL`.
#[derive(Debug, Default)]
pub struct NtfsVolumeIndex {
    pub volume_root: PathBuf,
    pub journal_id: u64,
    pub next_usn: i64,
    nodes: Vec<MftNode>,
    frn_to_slot: HashMap<u64, usize>,
}

impl NtfsVolumeIndex {
    #[must_use]
    pub fn new(volume_root: PathBuf) -> Self {
        Self {
            volume_root,
            journal_id: 0,
            next_usn: 0,
            nodes: Vec::new(),
            frn_to_slot: HashMap::new(),
        }
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.frn_to_slot.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.frn_to_slot.is_empty()
    }

    pub fn upsert(&mut self, frn: u64, parent_frn: u64, name: String, is_dir: bool) {
        self.upsert_with_attrs(frn, parent_frn, name, is_dir, EntryAttributes::default());
    }

    pub fn upsert_with_attrs(
        &mut self,
        frn: u64,
        parent_frn: u64,
        name: String,
        is_dir: bool,
        attributes: EntryAttributes,
    ) {
        let name_lower = name.to_lowercase();
        let pinyin_initials = if name.is_ascii() {
            String::new()
        } else {
            compute_pinyin_initials(&name)
        };
        if let Some(&slot) = self.frn_to_slot.get(&frn)
            && let Some(node) = self.nodes.get_mut(slot)
        {
            node.parent_frn = parent_frn;
            node.name = name;
            node.name_lower = name_lower;
            node.pinyin_initials = pinyin_initials;
            node.is_dir = is_dir;
            node.attributes = attributes;
            node.alive = true;
            return;
        }
        let slot = self.nodes.len();
        self.nodes.push(MftNode {
            frn,
            parent_frn,
            name,
            name_lower,
            pinyin_initials,
            is_dir,
            attributes,
            alive: true,
        });
        self.frn_to_slot.insert(frn, slot);
    }

    pub fn remove(&mut self, frn: u64) {
        if let Some(slot) = self.frn_to_slot.remove(&frn)
            && let Some(node) = self.nodes.get_mut(slot)
        {
            node.alive = false;
        }
    }

    /// Reconstruct full Windows path lazily on demand by walking the parent FRN chain.
    #[must_use]
    pub fn resolve_path(&self, slot: usize) -> Option<PathBuf> {
        self.resolve_visible_path(slot, true, true)
    }

    fn resolve_visible_path(
        &self,
        slot: usize,
        show_hidden: bool,
        show_super_hidden: bool,
    ) -> Option<PathBuf> {
        let mut chain: Vec<&str> = Vec::with_capacity(8);
        let mut cur = slot;
        for _ in 0..128 {
            let node = self.nodes.get(cur)?;
            if !node.alive {
                return None;
            }
            if (!show_hidden && node.attributes.hidden)
                || (!show_super_hidden && node.attributes.hidden && node.attributes.system)
            {
                return None;
            }
            chain.push(&node.name);
            if node.parent_frn == node.frn {
                break;
            }
            match self.frn_to_slot.get(&node.parent_frn) {
                Some(&parent_slot) => cur = parent_slot,
                None => break,
            }
        }
        let mut path = self.volume_root.clone();
        for part in chain.into_iter().rev() {
            path.push(part);
        }
        Some(path)
    }

    /// Instant sub-millisecond query over live index nodes, returning up to `limit` hits.
    /// Size stays `None` (rendered blank rather than misleading `0 B`) to preserve sub-ms latency.
    #[must_use]
    pub fn query(&self, query: &SearchQuery, limit: usize) -> Vec<FileEntry> {
        self.query_filtered(query, limit, true, true)
    }

    /// Query live MFT nodes respecting Explorer's `show_hidden` and `show_super_hidden` rules.
    #[must_use]
    pub fn query_filtered(
        &self,
        query: &SearchQuery,
        limit: usize,
        show_hidden: bool,
        show_super_hidden: bool,
    ) -> Vec<FileEntry> {
        self.query_filtered_under(query, None, limit, show_hidden, show_super_hidden)
    }

    /// Query live MFT nodes optionally restricted to a directory subtree `scope_root`.
    #[must_use]
    pub fn query_filtered_under(
        &self,
        query: &SearchQuery,
        scope_root: Option<&std::path::Path>,
        limit: usize,
        show_hidden: bool,
        show_super_hidden: bool,
    ) -> Vec<FileEntry> {
        if query.is_empty() || limit == 0 || query.size_filter.is_some() {
            return Vec::new();
        }
        let scope_lower = scope_root.map(|root| {
            let mut s = root.to_string_lossy().replace('/', "\\").to_lowercase();
            if !s.ends_with('\\') {
                s.push('\\');
            }
            s
        });
        let mut hits = Vec::with_capacity(limit.min(256));
        for (slot, node) in self.nodes.iter().enumerate() {
            if !node.alive {
                continue;
            }
            if !show_hidden && node.attributes.hidden {
                continue;
            }
            if !show_super_hidden && node.attributes.hidden && node.attributes.system {
                continue;
            }
            let ext = if node.is_dir {
                ""
            } else {
                node.name_lower
                    .rfind('.')
                    .filter(|&i| i > 0 && i + 1 < node.name_lower.len())
                    .map_or("", |i| &node.name_lower[i + 1..])
            };
            if query.matches_parts(&node.name_lower, &node.pinyin_initials, ext)
                && let Some(path) = self.resolve_visible_path(slot, show_hidden, show_super_hidden)
            {
                if let Some(ref prefix) = scope_lower {
                    let path_low = path.to_string_lossy().to_lowercase();
                    if !path_low.starts_with(prefix) {
                        continue;
                    }
                }
                hits.push(FileEntry::new(
                    node.name.clone(),
                    path,
                    if node.is_dir {
                        FileKind::Directory
                    } else {
                        FileKind::File
                    },
                    None,
                    None,
                    node.attributes,
                ));
                if hits.len() >= limit {
                    break;
                }
            }
        }
        hits
    }

    /// Synchronize an existing index incrementally via `FSCTL_READ_USN_JOURNAL`, or return
    /// `Err` if the journal rolled over / changed ID (caller then rebuilds or falls back).
    #[cfg(windows)]
    pub fn sync_incremental(&mut self, drive_letter: char) -> Result<(), MftError> {
        use std::ffi::c_void;
        use windows::Win32::Foundation::ERROR_HANDLE_EOF;
        use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_DIRECTORY;
        use windows::Win32::System::IO::DeviceIoControl;
        use windows::Win32::System::Ioctl::{
            FSCTL_READ_USN_JOURNAL, READ_USN_JOURNAL_DATA_V0, USN_REASON_BASIC_INFO_CHANGE,
            USN_REASON_FILE_CREATE, USN_REASON_FILE_DELETE, USN_REASON_RENAME_NEW_NAME,
            USN_RECORD_V2,
        };

        let volume = open_volume_read(drive_letter)?;
        let journal = query_usn_journal(volume.0)?;
        if journal.UsnJournalID != self.journal_id || self.next_usn < journal.FirstUsn {
            return Err(MftError {
                win32_code: None,
                message: "USN Journal ID 已变更或已轮转，需要重建索引".to_string(),
            });
        }
        if journal.NextUsn == self.next_usn {
            return Ok(());
        }

        let mut read_data = READ_USN_JOURNAL_DATA_V0 {
            StartUsn: self.next_usn,
            ReasonMask: USN_REASON_FILE_CREATE
                | USN_REASON_FILE_DELETE
                | USN_REASON_RENAME_NEW_NAME
                | USN_REASON_BASIC_INFO_CHANGE,
            ReturnOnlyOnClose: 0,
            Timeout: 0,
            BytesToWaitFor: 0,
            UsnJournalID: self.journal_id,
        };
        let mut buf = vec![0u8; 64 * 1024];

        while read_data.StartUsn < journal.NextUsn {
            let mut out_bytes = 0u32;
            // SAFETY: `read_data` and `buf` are valid buffers for `FSCTL_READ_USN_JOURNAL`.
            let res = unsafe {
                DeviceIoControl(
                    volume.0,
                    FSCTL_READ_USN_JOURNAL,
                    Some((&read_data as *const READ_USN_JOURNAL_DATA_V0).cast::<c_void>()),
                    std::mem::size_of::<READ_USN_JOURNAL_DATA_V0>() as u32,
                    Some(buf.as_mut_ptr().cast::<c_void>()),
                    buf.len() as u32,
                    Some(&mut out_bytes),
                    None,
                )
            };
            if let Err(err) = res {
                let code = (err.code().0 & 0xFFFF) as u32;
                if code == ERROR_HANDLE_EOF.0 {
                    break;
                }
                return Err(MftError {
                    win32_code: Some(code),
                    message: format!("读取 USN 增量日志失败: {err}"),
                });
            }
            if (out_bytes as usize) <= std::mem::size_of::<i64>() {
                break;
            }
            let next_usn = i64::from_ne_bytes(buf[0..8].try_into().unwrap_or([0; 8]));
            let mut offset = 8usize;
            let limit = out_bytes as usize;
            while offset + std::mem::size_of::<USN_RECORD_V2>() <= limit {
                // SAFETY: `offset` is bounded by `limit`; read unaligned USN record header.
                let rec = unsafe {
                    std::ptr::read_unaligned(buf.as_ptr().add(offset).cast::<USN_RECORD_V2>())
                };
                if rec.RecordLength == 0 || offset + (rec.RecordLength as usize) > limit {
                    break;
                }
                if (rec.Reason & USN_REASON_FILE_DELETE) != 0 {
                    self.remove(rec.FileReferenceNumber);
                } else if let Some(name) = decode_record_name(&buf, offset, &rec) {
                    let is_dir = (rec.FileAttributes & FILE_ATTRIBUTE_DIRECTORY.0) != 0;
                    self.upsert_with_attrs(
                        rec.FileReferenceNumber,
                        rec.ParentFileReferenceNumber,
                        name,
                        is_dir,
                        attrs_from_win32(rec.FileAttributes),
                    );
                }
                offset += rec.RecordLength as usize;
            }
            if next_usn <= read_data.StartUsn {
                break;
            }
            read_data.StartUsn = next_usn;
        }

        self.next_usn = read_data.StartUsn.max(journal.NextUsn);
        Ok(())
    }

    /// Build a live NTFS `$MFT` index for a Windows drive letter via `FSCTL_ENUM_USN_DATA`.
    #[cfg(windows)]
    pub fn build_from_ntfs_volume(drive_letter: char) -> Result<Self, MftError> {
        use std::ffi::c_void;
        use windows::Win32::Foundation::ERROR_HANDLE_EOF;
        use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_DIRECTORY;
        use windows::Win32::System::IO::DeviceIoControl;
        use windows::Win32::System::Ioctl::{FSCTL_ENUM_USN_DATA, MFT_ENUM_DATA_V0, USN_RECORD_V2};

        let volume = open_volume_read(drive_letter)?;
        let journal = query_usn_journal(volume.0)?;
        let mut enum_data = MFT_ENUM_DATA_V0 {
            StartFileReferenceNumber: 0,
            LowUsn: 0,
            // Use `i64::MAX` so existing files whose USN advances due to writes during the scan
            // are never skipped; `start_usn` is then replayed incrementally right after the walk.
            HighUsn: i64::MAX,
        };

        let mut index = Self::new(PathBuf::from(format!(
            r"{}:\",
            drive_letter.to_ascii_uppercase()
        )));
        index.journal_id = journal.UsnJournalID;
        index.next_usn = journal.NextUsn;
        let mut buf = vec![0u8; 64 * 1024];

        loop {
            let mut out_bytes = 0u32;
            // SAFETY: `enum_data` and `buf` are valid buffers sized for `FSCTL_ENUM_USN_DATA`.
            let res = unsafe {
                DeviceIoControl(
                    volume.0,
                    FSCTL_ENUM_USN_DATA,
                    Some((&enum_data as *const MFT_ENUM_DATA_V0).cast::<c_void>()),
                    std::mem::size_of::<MFT_ENUM_DATA_V0>() as u32,
                    Some(buf.as_mut_ptr().cast::<c_void>()),
                    buf.len() as u32,
                    Some(&mut out_bytes),
                    None,
                )
            };
            if let Err(err) = res {
                let code = (err.code().0 & 0xFFFF) as u32;
                if code == ERROR_HANDLE_EOF.0 {
                    break;
                }
                return Err(MftError {
                    win32_code: Some(code),
                    message: format!("枚举 NTFS MFT 失败: {err}"),
                });
            }
            if (out_bytes as usize) <= std::mem::size_of::<u64>() {
                break;
            }
            let next_frn = u64::from_ne_bytes(buf[0..8].try_into().unwrap_or([0; 8]));
            let mut offset = 8usize;
            let limit = out_bytes as usize;
            while offset + std::mem::size_of::<USN_RECORD_V2>() <= limit {
                // SAFETY: `offset` is bounded by `limit`; read unaligned USN record header.
                let rec = unsafe {
                    std::ptr::read_unaligned(buf.as_ptr().add(offset).cast::<USN_RECORD_V2>())
                };
                if rec.RecordLength == 0 || offset + (rec.RecordLength as usize) > limit {
                    break;
                }
                if let Some(name) = decode_record_name(&buf, offset, &rec) {
                    let is_dir = (rec.FileAttributes & FILE_ATTRIBUTE_DIRECTORY.0) != 0;
                    index.upsert_with_attrs(
                        rec.FileReferenceNumber,
                        rec.ParentFileReferenceNumber,
                        name,
                        is_dir,
                        attrs_from_win32(rec.FileAttributes),
                    );
                }
                offset += rec.RecordLength as usize;
            }
            enum_data.StartFileReferenceNumber = next_frn;
        }
        // Replay creations/deletions/renames that occurred while the full MFT walk ran.
        index.sync_incremental(drive_letter)?;
        Ok(index)
    }
}

#[cfg(windows)]
fn attrs_from_win32(raw: u32) -> EntryAttributes {
    use windows::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_READONLY, FILE_ATTRIBUTE_REPARSE_POINT,
        FILE_ATTRIBUTE_SYSTEM,
    };
    EntryAttributes {
        hidden: (raw & FILE_ATTRIBUTE_HIDDEN.0) != 0,
        system: (raw & FILE_ATTRIBUTE_SYSTEM.0) != 0,
        readonly: (raw & FILE_ATTRIBUTE_READONLY.0) != 0,
        reparse_point: (raw & FILE_ATTRIBUTE_REPARSE_POINT.0) != 0,
        cloud_state: crate::entry::parse_cloud_sync_state(raw),
    }
}

#[cfg(windows)]
struct VolumeHandle(windows::Win32::Foundation::HANDLE);

#[cfg(windows)]
impl Drop for VolumeHandle {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: Handle opened by `CreateFileW` and closed once on drop.
            let _ = unsafe { windows::Win32::Foundation::CloseHandle(self.0) };
        }
    }
}

#[cfg(windows)]
fn open_volume_read(drive_letter: char) -> Result<VolumeHandle, MftError> {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, FILE_GENERIC_READ, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    use windows::core::PCWSTR;

    let dev_path = format!(r"\\.\{}:", drive_letter.to_ascii_uppercase());
    let dev_w: Vec<u16> = std::ffi::OsStr::new(&dev_path)
        .encode_wide()
        .chain(Some(0))
        .collect();
    // SAFETY: `dev_w` is NUL-terminated UTF-16; returned handle is owned by `VolumeHandle`.
    let handle = unsafe {
        CreateFileW(
            PCWSTR(dev_w.as_ptr()),
            FILE_GENERIC_READ.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            Default::default(),
            None,
        )
    }
    .map_err(|e| MftError {
        win32_code: Some((e.code().0 & 0xFFFF) as u32),
        message: format!("无法打开 NTFS 卷 {dev_path} (需要管理员权限或索引服务): {e}"),
    })?;
    Ok(VolumeHandle(handle))
}

#[cfg(windows)]
fn query_usn_journal(
    volume: windows::Win32::Foundation::HANDLE,
) -> Result<windows::Win32::System::Ioctl::USN_JOURNAL_DATA_V0, MftError> {
    use std::ffi::c_void;
    use windows::Win32::System::IO::DeviceIoControl;
    use windows::Win32::System::Ioctl::{FSCTL_QUERY_USN_JOURNAL, USN_JOURNAL_DATA_V0};

    let mut journal = USN_JOURNAL_DATA_V0::default();
    let mut bytes_returned = 0u32;
    // SAFETY: `journal` is valid stack output buffer for `FSCTL_QUERY_USN_JOURNAL`.
    unsafe {
        DeviceIoControl(
            volume,
            FSCTL_QUERY_USN_JOURNAL,
            None,
            0,
            Some((&mut journal as *mut USN_JOURNAL_DATA_V0).cast::<c_void>()),
            std::mem::size_of::<USN_JOURNAL_DATA_V0>() as u32,
            Some(&mut bytes_returned),
            None,
        )
    }
    .map_err(|e| MftError {
        win32_code: Some((e.code().0 & 0xFFFF) as u32),
        message: format!("查询 NTFS USN Journal 失败: {e}"),
    })?;
    Ok(journal)
}

#[cfg(windows)]
fn decode_record_name(
    buf: &[u8],
    offset: usize,
    rec: &windows::Win32::System::Ioctl::USN_RECORD_V2,
) -> Option<String> {
    let name_off = offset + (rec.FileNameOffset as usize);
    let name_len = (rec.FileNameLength as usize) / 2;
    if name_off + name_len * 2 > offset + (rec.RecordLength as usize) {
        return None;
    }
    let mut utf16 = Vec::with_capacity(name_len);
    for i in 0..name_len {
        let lo = buf[name_off + i * 2];
        let hi = buf[name_off + i * 2 + 1];
        utf16.push(u16::from_le_bytes([lo, hi]));
    }
    Some(String::from_utf16_lossy(&utf16))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_style_mft_index_supports_upsert_rename_delete_and_pinyin() {
        let mut idx = NtfsVolumeIndex::new(PathBuf::from(r"C:\"));
        idx.upsert(10, 5, "工作文档".to_string(), true);
        idx.upsert(20, 10, "架构设计_2027.pdf".to_string(), false);
        idx.upsert(21, 10, "notes.txt".to_string(), false);

        let q = SearchQuery::parse("jgsj ext:pdf");
        let hits = idx.query(&q, 50);
        assert_eq!(hits.len(), 1);
        assert_eq!(
            hits[0].path,
            PathBuf::from(r"C:\工作文档\架构设计_2027.pdf")
        );
        assert_eq!(hits[0].size, None);

        // Incremental rename & delete keep cached index accurate.
        idx.upsert(20, 10, "终版架构_2027.pdf".to_string(), false);
        assert_eq!(idx.query(&SearchQuery::parse("zbjg ext:pdf"), 10).len(), 1);
        idx.remove(20);
        assert_eq!(idx.query(&SearchQuery::parse("zbjg ext:pdf"), 10).len(), 0);
    }

    #[test]
    fn corrupted_mft_parent_cycle_terminates_safely() {
        let mut idx = NtfsVolumeIndex::new(PathBuf::from(r"C:\"));
        idx.upsert(100, 101, "loop_a".to_string(), true);
        idx.upsert(101, 100, "loop_b".to_string(), true);
        assert!(idx.resolve_path(0).is_some());
    }
}

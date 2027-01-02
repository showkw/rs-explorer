pub mod tar;

use std::collections::{BTreeMap, HashSet};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use chrono::{Local, TimeZone};

use crate::CoreError;
use crate::entry::{EntryAttributes, FileEntry, FileKind};

const SIG_EOCD: u32 = 0x0605_4b50;
const SIG_ZIP64_LOCATOR: u32 = 0x0706_4b50;
const SIG_ZIP64_EOCD: u32 = 0x0606_4b50;
const SIG_CD_HEADER: u32 = 0x0201_4b50;
const MAX_EOCD_SCAN: u64 = 65_557;
const MAX_CD_BYTES: u64 = 64 * 1024 * 1024;
const MAX_ZIP_ENTRIES: usize = 200_000;

/// Pure syntactic (zero filesystem I/O!) check splitting a path that has a `.zip` ancestor
/// segment (e.g. `D:\demo.zip\src\main.rs` -> `("D:\\demo.zip", "src/main.rs")`).
/// Safe to call from UI/render threads; authoritative disk verification runs in `DirectoryLoader`.
#[must_use]
pub fn split_zip_virtual_path_lexical(path: &Path) -> Option<(PathBuf, String)> {
    if is_zip_ext(path) {
        return Some((path.to_path_buf(), String::new()));
    }
    let mut cur = path;
    let mut tail_parts: Vec<String> = Vec::new();
    while let Some(parent) = cur.parent() {
        if let Some(name) = cur.file_name() {
            tail_parts.push(name.to_string_lossy().into_owned());
        }
        if is_zip_ext(parent) {
            tail_parts.reverse();
            return Some((parent.to_path_buf(), tail_parts.join("/")));
        }
        cur = parent;
    }
    None
}

/// Split a path that points either to an existing `.zip` file (`inner = ""`) or a virtual folder/
/// file nested inside a `.zip` file (background worker only — probes filesystem with `is_file()`).
#[must_use]
pub fn split_zip_virtual_path(path: &Path) -> Option<(PathBuf, String)> {
    if is_zip_ext(path) && path.is_file() {
        return Some((path.to_path_buf(), String::new()));
    }
    let mut cur = path;
    let mut tail_parts: Vec<String> = Vec::new();
    while let Some(parent) = cur.parent() {
        if let Some(name) = cur.file_name() {
            tail_parts.push(name.to_string_lossy().into_owned());
        }
        if is_zip_ext(parent) && parent.is_file() {
            tail_parts.reverse();
            return Some((parent.to_path_buf(), tail_parts.join("/")));
        }
        cur = parent;
    }
    None
}

#[inline]
#[must_use]
pub fn is_zip_ext(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("zip") || e.eq_ignore_ascii_case("tar"))
}

/// Read ONLY the ZIP/ZIP64 Central Directory (zero decompression) and materialize immediate
/// children under `inner_prefix`, suitable for synchronous calls/tests.
pub fn list_zip_directory(
    zip_path: &Path,
    inner_prefix: &str,
) -> Result<Vec<FileEntry>, CoreError> {
    let mut all = Vec::new();
    stream_zip_directory(
        zip_path,
        inner_prefix,
        |mut batch| {
            all.append(&mut batch);
            true
        },
        || false,
    )?;
    Ok(all)
}

/// Stream immediate children under `inner_prefix` from a ZIP/ZIP64 Central Directory with
/// periodic generation cancellation (`is_cancelled`) and batched delivery (`on_batch`),
/// failing explicitly on corrupt, truncated, or over-limit archives instead of silently dropping entries.
pub fn stream_zip_directory<F, C>(
    zip_path: &Path,
    inner_prefix: &str,
    mut on_batch: F,
    mut is_cancelled: C,
) -> Result<usize, CoreError>
where
    F: FnMut(Vec<FileEntry>) -> bool,
    C: FnMut() -> bool,
{
    if is_cancelled() {
        return Ok(0);
    }
    if zip_path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("tar"))
    {
        return tar::stream_tar_directory(zip_path, inner_prefix, on_batch, is_cancelled);
    }
    let mut file = File::open(zip_path).map_err(|source| CoreError::Io {
        path: zip_path.to_path_buf(),
        source,
    })?;
    let file_len = file
        .metadata()
        .map_err(|source| CoreError::Io {
            path: zip_path.to_path_buf(),
            source,
        })?
        .len();

    let (cd_offset, cd_size, total_records) = locate_central_directory(&mut file, file_len)
        .map_err(|msg| CoreError::Io {
            path: zip_path.to_path_buf(),
            source: std::io::Error::new(std::io::ErrorKind::InvalidData, msg),
        })?;

    if cd_size == 0 && total_records == 0 {
        return Ok(0);
    }
    if cd_size == 0 || total_records == 0 {
        return Err(CoreError::Io {
            path: zip_path.to_path_buf(),
            source: std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "Inconsistent ZIP central directory size and record count",
            ),
        });
    }
    if total_records > MAX_ZIP_ENTRIES as u64 {
        return Err(CoreError::Io {
            path: zip_path.to_path_buf(),
            source: std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("ZIP 压缩包包含 {total_records} 项，超过直浏览上限 ({MAX_ZIP_ENTRIES})"),
            ),
        });
    }
    if cd_size > MAX_CD_BYTES
        || cd_offset
            .checked_add(cd_size)
            .is_none_or(|end| end > file_len)
    {
        return Err(CoreError::Io {
            path: zip_path.to_path_buf(),
            source: std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "ZIP central directory bounds out of range",
            ),
        });
    }
    if is_cancelled() {
        return Ok(0);
    }

    file.seek(SeekFrom::Start(cd_offset))
        .map_err(|source| CoreError::Io {
            path: zip_path.to_path_buf(),
            source,
        })?;
    let mut cd = vec![0u8; cd_size as usize];
    file.read_exact(&mut cd).map_err(|source| CoreError::Io {
        path: zip_path.to_path_buf(),
        source,
    })?;

    let prefix_norm = normalize_inner_prefix(inner_prefix);
    let mut dirs_seen: BTreeMap<String, Option<i64>> = BTreeMap::new();
    let mut files_seen: HashSet<String> = HashSet::new();
    let mut batch = Vec::with_capacity(2048);
    let mut emitted = 0usize;
    let base_virtual = if prefix_norm.is_empty() {
        zip_path.to_path_buf()
    } else {
        let mut p = zip_path.to_path_buf();
        for seg in prefix_norm.split('/').filter(|s| !s.is_empty()) {
            p.push(seg);
        }
        p
    };

    let mut pos = 0usize;
    let expected = total_records as usize;
    for rec_idx in 0..expected {
        if (rec_idx & 0x7FF) == 0 && is_cancelled() {
            return Ok(emitted);
        }
        if pos + 46 > cd.len() || read_u32(&cd, pos) != SIG_CD_HEADER {
            return Err(CoreError::Io {
                path: zip_path.to_path_buf(),
                source: std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "Corrupt or truncated ZIP central directory",
                ),
            });
        }
        let dos_time = read_u16(&cd, pos + 12);
        let dos_date = read_u16(&cd, pos + 14);
        let raw_uncomp = u64::from(read_u32(&cd, pos + 24));
        let name_len = read_u16(&cd, pos + 28) as usize;
        let extra_len = read_u16(&cd, pos + 30) as usize;
        let comment_len = read_u16(&cd, pos + 32) as usize;
        let name_start = pos + 46;
        let extra_start = name_start + name_len;
        let next_pos = extra_start
            .saturating_add(extra_len)
            .saturating_add(comment_len);
        if next_pos > cd.len() {
            return Err(CoreError::Io {
                path: zip_path.to_path_buf(),
                source: std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "Truncated ZIP central directory entry",
                ),
            });
        }

        let raw_name = String::from_utf8_lossy(&cd[name_start..extra_start]);
        let uncomp_size = if raw_uncomp == 0xFFFF_FFFF {
            parse_zip64_extra_uncomp_size(&cd[extra_start..extra_start + extra_len])
                .unwrap_or(raw_uncomp)
        } else {
            raw_uncomp
        };
        let modified = dos_datetime_to_unix(dos_date, dos_time);
        pos = next_pos;

        let Some(clean_rel) = sanitize_zip_member_path(&raw_name) else {
            continue;
        };
        let is_explicit_dir = raw_name.ends_with('/') || raw_name.ends_with('\\');
        let rest = if prefix_norm.is_empty() {
            clean_rel.as_str()
        } else if let Some(after) = clean_rel.strip_prefix(&prefix_norm) {
            after
        } else {
            continue;
        };
        if rest.is_empty() {
            continue;
        }

        if let Some((first_dir, _)) = rest.split_once('/') {
            if !first_dir.is_empty() {
                dirs_seen
                    .entry(first_dir.to_string())
                    .and_modify(|m| {
                        if m.is_none() {
                            *m = modified;
                        }
                    })
                    .or_insert(modified);
            }
        } else if is_explicit_dir {
            dirs_seen.entry(rest.to_string()).or_insert(modified);
        } else if files_seen.insert(rest.to_string()) {
            let entry_path = base_virtual.join(rest);
            batch.push(FileEntry::new(
                rest.to_string(),
                entry_path,
                FileKind::File,
                Some(uncomp_size),
                modified,
                EntryAttributes {
                    readonly: true,
                    ..EntryAttributes::default()
                },
            ));
            emitted += 1;
            if batch.len() >= 2048 {
                let emit = std::mem::replace(&mut batch, Vec::with_capacity(2048));
                if !on_batch(emit) {
                    return Ok(emitted);
                }
            }
        }
    }

    for (dir_name, modified) in dirs_seen {
        if is_cancelled() {
            return Ok(emitted);
        }
        let entry_path = base_virtual.join(&dir_name);
        batch.push(FileEntry::new(
            dir_name,
            entry_path,
            FileKind::Directory,
            None,
            modified,
            EntryAttributes {
                readonly: true,
                ..EntryAttributes::default()
            },
        ));
        emitted += 1;
        if batch.len() >= 2048 {
            let emit = std::mem::replace(&mut batch, Vec::with_capacity(2048));
            if !on_batch(emit) {
                return Ok(emitted);
            }
        }
    }

    if !batch.is_empty() && !is_cancelled() {
        let _ = on_batch(batch);
    }

    Ok(emitted)
}

/// Sanitize a ZIP member path against Zip-Slip (`..` traversal or leading drive/slash).
#[must_use]
pub fn sanitize_zip_member_path(raw: &str) -> Option<String> {
    let mut parts = Vec::new();
    for seg in raw.split(['/', '\\']) {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." || seg.contains(':') {
            return None;
        }
        parts.push(seg);
    }
    if parts.is_empty() {
        return None;
    }
    Some(parts.join("/"))
}

fn normalize_inner_prefix(prefix: &str) -> String {
    let trimmed = prefix.trim_matches(['/', '\\']).replace('\\', "/");
    if trimmed.is_empty() {
        String::new()
    } else {
        format!("{trimmed}/")
    }
}

fn locate_central_directory(file: &mut File, file_len: u64) -> Result<(u64, u64, u64), String> {
    if file_len < 22 {
        return Err("File is too small to be a valid ZIP archive".to_string());
    }
    let scan_len = file_len.min(MAX_EOCD_SCAN) as usize;
    let scan_start = file_len - scan_len as u64;
    file.seek(SeekFrom::Start(scan_start))
        .map_err(|e| e.to_string())?;
    let mut tail = vec![0u8; scan_len];
    file.read_exact(&mut tail).map_err(|e| e.to_string())?;

    let mut eocd_rel = None;
    for i in (0..=scan_len - 22).rev() {
        if read_u32(&tail, i) == SIG_EOCD {
            let comment_len = read_u16(&tail, i + 20) as usize;
            if i + 22 + comment_len == scan_len {
                eocd_rel = Some(i);
                break;
            }
        }
    }
    let eocd_pos = eocd_rel.ok_or_else(|| "ZIP End of Central Directory not found".to_string())?;
    let total = u64::from(read_u16(&tail, eocd_pos + 10));
    let cd_size = u64::from(read_u32(&tail, eocd_pos + 12));
    let cd_off = u64::from(read_u32(&tail, eocd_pos + 16));

    // Check optional ZIP64 EOCD Locator immediately preceding standard EOCD.
    if (total == 0xFFFF || cd_size == 0xFFFF_FFFF || cd_off == 0xFFFF_FFFF)
        && eocd_pos >= 20
        && read_u32(&tail, eocd_pos - 20) == SIG_ZIP64_LOCATOR
    {
        let zip64_eocd_off = read_u64(&tail, eocd_pos - 12);
        let Some(end) = zip64_eocd_off.checked_add(56) else {
            return Err("Invalid ZIP64 EOCD offset overflow".to_string());
        };
        if end > file_len {
            return Err("Invalid ZIP64 EOCD offset out of bounds".to_string());
        }
        file.seek(SeekFrom::Start(zip64_eocd_off))
            .map_err(|e| e.to_string())?;
        let mut z64 = [0u8; 56];
        file.read_exact(&mut z64).map_err(|e| e.to_string())?;
        if read_u32(&z64, 0) != SIG_ZIP64_EOCD {
            return Err("Invalid ZIP64 EOCD signature".to_string());
        }
        let z_total = read_u64(&z64, 32);
        let z_size = read_u64(&z64, 40);
        let z_off = read_u64(&z64, 48);
        return Ok((z_off, z_size, z_total));
    }

    Ok((cd_off, cd_size, total))
}

fn parse_zip64_extra_uncomp_size(extra: &[u8]) -> Option<u64> {
    let mut pos = 0usize;
    while pos + 4 <= extra.len() {
        let header_id = read_u16(extra, pos);
        let data_len = read_u16(extra, pos + 2) as usize;
        pos += 4;
        if pos + data_len > extra.len() {
            break;
        }
        if header_id == 0x0001 && data_len >= 8 {
            return Some(read_u64(extra, pos));
        }
        pos += data_len;
    }
    None
}

fn dos_datetime_to_unix(dos_date: u16, dos_time: u16) -> Option<i64> {
    if dos_date == 0 {
        return None;
    }
    let year = i32::from((dos_date >> 9) & 0x7F) + 1980;
    let month = u32::from((dos_date >> 5) & 0x0F);
    let day = u32::from(dos_date & 0x1F);
    let hour = u32::from((dos_time >> 11) & 0x1F);
    let min = u32::from((dos_time >> 5) & 0x3F);
    let sec = u32::from((dos_time & 0x1F) * 2).min(59);
    Local
        .with_ymd_and_hms(year, month, day, hour, min, sec)
        .single()
        .map(|dt| dt.timestamp())
}

#[inline]
fn read_u16(b: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([b[off], b[off + 1]])
}

#[inline]
fn read_u32(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

#[inline]
fn read_u64(b: &[u8], off: usize) -> u64 {
    u64::from_le_bytes([
        b[off],
        b[off + 1],
        b[off + 2],
        b[off + 3],
        b[off + 4],
        b[off + 5],
        b[off + 6],
        b[off + 7],
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::tempdir;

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

        let src_items = list_zip_directory(&zip_path, "src").expect("list src");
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
}

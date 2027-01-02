use std::collections::{BTreeMap, HashSet};
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::Path;

use crate::CoreError;
use crate::entry::{EntryAttributes, FileEntry, FileKind};

use super::sanitize_zip_member_path;

const TAR_BLOCK_SIZE: usize = 512;
const MAX_TAR_ENTRIES: usize = 200_000;
const MAX_META_PAYLOAD: usize = 64 * 1024;

#[derive(Default)]
struct PaxOverrides {
    path: Option<String>,
    size: Option<u64>,
    mtime: Option<i64>,
}

/// Stream immediate virtual children under `inner_prefix` from a POSIX USTAR / GNU / PAX `.tar`
/// archive without decompressing or reading file bodies (seeks directly between 512-byte headers).
pub fn stream_tar_directory<F, C>(
    tar_path: &Path,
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
    let mut file = File::open(tar_path).map_err(|source| CoreError::Io {
        path: tar_path.to_path_buf(),
        source,
    })?;
    let file_len = file
        .metadata()
        .map_err(|source| CoreError::Io {
            path: tar_path.to_path_buf(),
            source,
        })?
        .len();

    let norm_prefix = inner_prefix.trim_matches(['/', '\\']).replace('\\', "/");
    let mut dirs: HashSet<String> = HashSet::new();
    let mut files: BTreeMap<String, (u64, Option<i64>)> = BTreeMap::new();

    let mut gnu_long_name: Option<String> = None;
    let mut global_pax = PaxOverrides::default();
    let mut next_pax = PaxOverrides::default();
    let mut header = [0u8; TAR_BLOCK_SIZE];
    let mut zero_blocks = 0u8;
    let mut count = 0usize;

    loop {
        if count.is_multiple_of(512) && is_cancelled() {
            return Ok(0);
        }
        let pos = file.stream_position().map_err(|source| CoreError::Io {
            path: tar_path.to_path_buf(),
            source,
        })?;
        if pos >= file_len {
            break;
        }
        if file_len - pos < TAR_BLOCK_SIZE as u64 {
            return Err(tar_corrupt(tar_path, "TAR 归档头部被截断"));
        }
        file.read_exact(&mut header)
            .map_err(|source| CoreError::Io {
                path: tar_path.to_path_buf(),
                source,
            })?;

        if header.iter().all(|&b| b == 0) {
            zero_blocks += 1;
            if zero_blocks >= 2 {
                break;
            }
            continue;
        }
        zero_blocks = 0;

        if !verify_tar_checksum(&header) {
            return Err(tar_corrupt(tar_path, "无效或损坏的 TAR 文件头校验和"));
        }

        count += 1;
        if count > MAX_TAR_ENTRIES {
            return Err(tar_corrupt(tar_path, "TAR 归档条目数量超出安全浏览上限"));
        }

        let typeflag = header[156];
        let hdr_size = parse_tar_number(&header[124..136])
            .ok_or_else(|| tar_corrupt(tar_path, "TAR 条目大小字段损坏"))?;
        let data_start = pos + TAR_BLOCK_SIZE as u64;

        // Extended headers ALWAYS use their own `hdr_size`, never a pending PAX `size` override.
        if matches!(typeflag, b'L' | b'x' | b'g' | b'K' | b'V' | b'X') {
            let meta_padded = round_up_512(hdr_size)
                .ok_or_else(|| tar_corrupt(tar_path, "TAR 扩展头大小溢出"))?;
            let meta_next = data_start
                .checked_add(meta_padded)
                .filter(|&end| end <= file_len)
                .ok_or_else(|| tar_corrupt(tar_path, "TAR 扩展头内容超出文件范围"))?;
            match typeflag {
                b'L' => {
                    if hdr_size as usize <= MAX_META_PAYLOAD {
                        let mut buf = vec![0u8; hdr_size as usize];
                        file.read_exact(&mut buf).map_err(|source| CoreError::Io {
                            path: tar_path.to_path_buf(),
                            source,
                        })?;
                        let trimmed = buf.split(|&b| b == 0).next().unwrap_or(&buf);
                        gnu_long_name = Some(String::from_utf8_lossy(trimmed).into_owned());
                    }
                }
                b'x' | b'g' => {
                    if hdr_size as usize <= MAX_META_PAYLOAD {
                        let mut buf = vec![0u8; hdr_size as usize];
                        file.read_exact(&mut buf).map_err(|source| CoreError::Io {
                            path: tar_path.to_path_buf(),
                            source,
                        })?;
                        let target = if typeflag == b'g' {
                            &mut global_pax
                        } else {
                            &mut next_pax
                        };
                        parse_pax_records(&buf, target)
                            .map_err(|msg| tar_corrupt(tar_path, msg))?;
                    }
                }
                _ => {
                    gnu_long_name = None;
                    next_pax = PaxOverrides::default();
                }
            }
            file.seek(SeekFrom::Start(meta_next))
                .map_err(|source| CoreError::Io {
                    path: tar_path.to_path_buf(),
                    source,
                })?;
            continue;
        }

        let hdr_mtime = parse_tar_number(&header[136..148]).map(|v| v as i64);
        let size = next_pax.size.or(global_pax.size).unwrap_or(hdr_size);
        let mtime = next_pax.mtime.or(global_pax.mtime).or(hdr_mtime);
        let padded_size =
            round_up_512(size).ok_or_else(|| tar_corrupt(tar_path, "TAR 条目大小溢出"))?;
        let next_off = data_start
            .checked_add(padded_size)
            .filter(|&end| end <= file_len)
            .ok_or_else(|| tar_corrupt(tar_path, "TAR 条目内容超出文件范围"))?;

        // Always consume both single-entry overrides so GNU LongName never leaks to the next item.
        let pax_path = next_pax.path.take();
        let gnu_path = gnu_long_name.take();
        let raw_name = pax_path
            .or(gnu_path)
            .or_else(|| global_pax.path.clone())
            .unwrap_or_else(|| decode_ustar_path(&header));
        next_pax = PaxOverrides::default();

        file.seek(SeekFrom::Start(next_off))
            .map_err(|source| CoreError::Io {
                path: tar_path.to_path_buf(),
                source,
            })?;

        let is_dir = typeflag == b'5' || (raw_name.ends_with('/') && is_regular_tar_file(typeflag));
        let is_reg = !is_dir && is_regular_tar_file(typeflag);
        let Some(clean) = sanitize_zip_member_path(&raw_name) else {
            continue;
        };
        if !is_dir && !is_reg {
            // Non-regular entries (symlinks, hardlinks, device nodes) are not extractable;
            // remove any shadowed prior entry so browse & extract stay consistent.
            if norm_prefix.is_empty() {
                files.remove(&clean);
            } else if let Some(rest) = clean.strip_prefix(&norm_prefix)
                && let Some(after) = rest.strip_prefix('/')
            {
                files.remove(after);
            }
            continue;
        }

        let rel = if norm_prefix.is_empty() {
            clean.as_str()
        } else if let Some(rest) = clean.strip_prefix(&norm_prefix) {
            if let Some(after) = rest.strip_prefix('/') {
                after
            } else {
                continue;
            }
        } else {
            continue;
        };
        if rel.is_empty() {
            continue;
        }
        if let Some((head, _)) = rel.split_once('/') {
            dirs.insert(head.to_string());
        } else if is_dir {
            dirs.insert(rel.to_string());
        } else {
            files.insert(rel.to_string(), (size, mtime));
        }
    }

    if is_cancelled() {
        return Ok(0);
    }

    let base_virtual = if norm_prefix.is_empty() {
        tar_path.to_path_buf()
    } else {
        tar_path.join(norm_prefix.replace('/', "\\"))
    };

    let mut total = 0usize;
    let mut batch = Vec::with_capacity(512);
    let mut emit_entry = |entry: FileEntry| -> bool {
        total += 1;
        batch.push(entry);
        if batch.len() >= 512 {
            let chunk = std::mem::replace(&mut batch, Vec::with_capacity(512));
            return on_batch(chunk);
        }
        true
    };

    for dir_name in dirs {
        if is_cancelled() {
            return Ok(total);
        }
        let path = base_virtual.join(&dir_name);
        if !emit_entry(FileEntry::new(
            dir_name,
            path,
            FileKind::Directory,
            None,
            None,
            EntryAttributes::default(),
        )) {
            return Ok(total);
        }
    }

    for (file_name, (fsize, mtime)) in files {
        if is_cancelled() {
            return Ok(total);
        }
        let path = base_virtual.join(&file_name);
        if !emit_entry(FileEntry::new(
            file_name,
            path,
            FileKind::File,
            Some(fsize),
            mtime,
            EntryAttributes::default(),
        )) {
            return Ok(total);
        }
    }

    if !batch.is_empty() && !is_cancelled() {
        let _ = on_batch(batch);
    }
    Ok(total)
}

/// Pure-Rust zero-process single-member extraction from a `.tar` archive directly into `dest_file`.
/// Scans the full archive so duplicate appended members resolve to the LAST version (matching browse).
pub fn extract_tar_member_to_file(
    tar_path: &Path,
    clean_member: &str,
    dest_file: &Path,
) -> io::Result<bool> {
    let mut file = File::open(tar_path)?;
    let file_len = file.metadata()?.len();
    let mut header = [0u8; TAR_BLOCK_SIZE];
    let mut gnu_long_name: Option<String> = None;
    let mut global_pax = PaxOverrides::default();
    let mut next_pax = PaxOverrides::default();
    let mut zero_blocks = 0u8;
    let mut count = 0usize;
    let mut last_match: Option<(u64, u64)> = None;

    loop {
        let pos = file.stream_position()?;
        if pos >= file_len || file_len - pos < TAR_BLOCK_SIZE as u64 {
            break;
        }
        file.read_exact(&mut header)?;
        if header.iter().all(|&b| b == 0) {
            zero_blocks += 1;
            if zero_blocks >= 2 {
                break;
            }
            continue;
        }
        zero_blocks = 0;
        if !verify_tar_checksum(&header) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "invalid tar header checksum",
            ));
        }
        count += 1;
        if count > MAX_TAR_ENTRIES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "tar entry limit exceeded",
            ));
        }

        let typeflag = header[156];
        let hdr_size = parse_tar_number(&header[124..136])
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "invalid tar size"))?;
        let data_start = pos + TAR_BLOCK_SIZE as u64;

        if matches!(typeflag, b'L' | b'x' | b'g' | b'K' | b'V' | b'X') {
            let meta_padded = round_up_512(hdr_size)
                .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "tar size overflow"))?;
            let meta_next = data_start
                .checked_add(meta_padded)
                .filter(|&end| end <= file_len)
                .ok_or_else(|| {
                    io::Error::new(io::ErrorKind::UnexpectedEof, "tar member truncated")
                })?;
            match typeflag {
                b'L' => {
                    if hdr_size as usize <= MAX_META_PAYLOAD {
                        let mut buf = vec![0u8; hdr_size as usize];
                        file.read_exact(&mut buf)?;
                        let trimmed = buf.split(|&b| b == 0).next().unwrap_or(&buf);
                        gnu_long_name = Some(String::from_utf8_lossy(trimmed).into_owned());
                    }
                }
                b'x' | b'g' => {
                    if hdr_size as usize <= MAX_META_PAYLOAD {
                        let mut buf = vec![0u8; hdr_size as usize];
                        file.read_exact(&mut buf)?;
                        let target = if typeflag == b'g' {
                            &mut global_pax
                        } else {
                            &mut next_pax
                        };
                        parse_pax_records(&buf, target)
                            .map_err(|msg| io::Error::new(io::ErrorKind::InvalidData, msg))?;
                    }
                }
                _ => {
                    gnu_long_name = None;
                    next_pax = PaxOverrides::default();
                }
            }
            file.seek(SeekFrom::Start(meta_next))?;
            continue;
        }

        let size = next_pax.size.or(global_pax.size).unwrap_or(hdr_size);
        let padded = round_up_512(size)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "tar size overflow"))?;
        let next_off = data_start
            .checked_add(padded)
            .filter(|&end| end <= file_len)
            .ok_or_else(|| io::Error::new(io::ErrorKind::UnexpectedEof, "tar member truncated"))?;

        let pax_path = next_pax.path.take();
        let gnu_path = gnu_long_name.take();
        let raw_name = pax_path
            .or(gnu_path)
            .or_else(|| global_pax.path.clone())
            .unwrap_or_else(|| decode_ustar_path(&header));
        next_pax = PaxOverrides::default();

        if sanitize_zip_member_path(&raw_name).as_deref() == Some(clean_member) {
            if is_regular_tar_file(typeflag) && !raw_name.ends_with('/') {
                last_match = Some((data_start, size));
            } else {
                last_match = None;
            }
        }

        file.seek(SeekFrom::Start(next_off))?;
    }

    let Some((data_start, size)) = last_match else {
        return Ok(false);
    };
    file.seek(SeekFrom::Start(data_start))?;
    if let Some(parent) = dest_file.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut out = File::create(dest_file)?;
    let mut remaining = size;
    let mut chunk = vec![0u8; 64 * 1024];
    while remaining > 0 {
        let to_read = (remaining as usize).min(chunk.len());
        file.read_exact(&mut chunk[..to_read])?;
        out.write_all(&chunk[..to_read])?;
        remaining -= to_read as u64;
    }
    out.flush()?;
    Ok(true)
}

#[inline]
const fn is_regular_tar_file(typeflag: u8) -> bool {
    matches!(typeflag, 0 | b'0')
}

fn tar_corrupt(path: &Path, msg: &str) -> CoreError {
    CoreError::Io {
        path: path.to_path_buf(),
        source: io::Error::new(io::ErrorKind::InvalidData, msg),
    }
}

fn verify_tar_checksum(hdr: &[u8; TAR_BLOCK_SIZE]) -> bool {
    let Some(expected) = parse_tar_number(&hdr[148..156]) else {
        return false;
    };
    let mut unsigned_sum = 0u64;
    let mut signed_sum = 0i64;
    for (idx, &b) in hdr.iter().enumerate() {
        let byte = if (148..156).contains(&idx) { b' ' } else { b };
        unsigned_sum += u64::from(byte);
        signed_sum += i64::from(byte as i8);
    }
    unsigned_sum == expected || (signed_sum >= 0 && signed_sum as u64 == expected)
}

fn parse_tar_number(field: &[u8]) -> Option<u64> {
    if field.is_empty() {
        return None;
    }
    // GNU base-256 unsigned binary encoding: reject negative values (0xC0..=0xFF) & u64 overflow.
    if (field[0] & 0x80) != 0 {
        if (field[0] & 0x40) != 0 {
            return None;
        }
        let mut val = u64::from(field[0] & 0x7F);
        for &b in &field[1..] {
            val = val.checked_mul(256)?.checked_add(u64::from(b))?;
        }
        return Some(val);
    }
    let s = std::str::from_utf8(field)
        .ok()?
        .trim_matches(|c: char| c == '\0' || c.is_ascii_whitespace());
    if s.is_empty() {
        return Some(0);
    }
    u64::from_str_radix(s, 8).ok()
}

fn round_up_512(size: u64) -> Option<u64> {
    let rem = size % 512;
    if rem == 0 {
        Some(size)
    } else {
        size.checked_add(512 - rem)
    }
}

fn decode_ustar_path(hdr: &[u8; TAR_BLOCK_SIZE]) -> String {
    let name_bytes = hdr[0..100].split(|&b| b == 0).next().unwrap_or_default();
    let name = String::from_utf8_lossy(name_bytes);
    let is_ustar = &hdr[257..262] == b"ustar";
    if is_ustar {
        let prefix_bytes = hdr[345..500].split(|&b| b == 0).next().unwrap_or_default();
        if !prefix_bytes.is_empty() {
            let prefix = String::from_utf8_lossy(prefix_bytes);
            return format!("{prefix}/{name}");
        }
    }
    name.into_owned()
}

fn parse_pax_records(buf: &[u8], out: &mut PaxOverrides) -> Result<(), &'static str> {
    let mut i = 0usize;
    while i < buf.len() {
        let Some(sp_rel) = buf[i..].iter().position(|&b| b == b' ') else {
            return Err("PAX 扩展头缺少长度分隔符");
        };
        let Ok(len_str) = std::str::from_utf8(&buf[i..i + sp_rel]) else {
            return Err("PAX 扩展头长度字段无效");
        };
        let Ok(rec_len) = len_str.parse::<usize>() else {
            return Err("PAX 扩展头长度解析失败");
        };
        let body_start = i
            .checked_add(sp_rel)
            .and_then(|v| v.checked_add(1))
            .ok_or("PAX 记录偏移溢出")?;
        let rec_end = i.checked_add(rec_len).ok_or("PAX 记录长度溢出")?;
        if rec_len <= sp_rel + 1 || rec_end > buf.len() {
            return Err("PAX 扩展头记录长度越界");
        }
        let body = &buf[body_start..rec_end];
        let trimmed = body.strip_suffix(b"\n").unwrap_or(body);
        if let Some(eq) = trimmed.iter().position(|&b| b == b'=') {
            let key = &trimmed[..eq];
            let val = &trimmed[eq + 1..];
            match key {
                b"path" => out.path = Some(String::from_utf8_lossy(val).into_owned()),
                b"size" => {
                    if let Ok(s) = std::str::from_utf8(val) {
                        out.size = s.parse::<u64>().ok();
                    }
                }
                b"mtime" => {
                    if let Ok(s) = std::str::from_utf8(val) {
                        let secs = s.split('.').next().unwrap_or(s);
                        out.mtime = secs.parse::<i64>().ok();
                    }
                }
                _ => {}
            }
        }
        i = rec_end;
    }
    Ok(())
}

#[cfg(test)]
#[path = "tar_tests.rs"]
mod tests;

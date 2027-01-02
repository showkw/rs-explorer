use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use chrono::{Datelike, Local, TimeZone};

use crate::CoreError;
use crate::entry::{EntryAttributes, FileEntry, FileKind};

use super::libarchive_io::{
    TempDirGuard, atomic_publish_no_replace, build_tar_command, create_unique_dir,
    decode_platform_bytes, run_bounded_command,
};
pub use super::libarchive_io::{resolve_system_tar_exe, verify_safe_extracted_file};
use super::sanitize_zip_member_path;

/// Maximum bytes accepted from `tar.exe -tvf` stdout (16 MiB).
pub const MAX_TAR_STDOUT_BYTES: usize = 16 * 1024 * 1024;
/// Maximum wall-clock duration permitted for a single `tar.exe` invocation (15 seconds).
pub const TAR_INVOCATION_TIMEOUT: Duration = Duration::from_secs(15);
const MAX_LIBARCHIVE_ENTRIES: usize = 200_000;

/// Parsed single line from `bsdtar -tvf` verbose listing output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TarVerboseEntry {
    pub path: String,
    pub is_dir: bool,
    pub size: u64,
    pub modified: Option<i64>,
}

/// Stream immediate virtual children under `inner_prefix` from a `.7z`/`.tar.gz`/`.tgz`/`.tar.xz`/
/// `.tar.zst`/`.rar` archive using Windows' built-in `bsdtar` (`libarchive`) with strict stdout cap
/// (<= 16 MiB), timeout (<= 15s), generation cancellation, and Tar-Slip / symlink rejection.
pub fn stream_libarchive_directory<F, C>(
    archive_path: &Path,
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
    let tar_exe = resolve_system_tar_exe().map_err(|source| CoreError::Io {
        path: archive_path.to_path_buf(),
        source,
    })?;
    if !archive_path.is_file() {
        return Err(CoreError::Io {
            path: archive_path.to_path_buf(),
            source: io::Error::new(io::ErrorKind::NotFound, "归档文件不存在"),
        });
    }

    let mut cmd = build_tar_command(&tar_exe);
    cmd.arg("--numeric-owner").arg("-tvf").arg(archive_path);

    let out = run_bounded_command(
        cmd,
        TAR_INVOCATION_TIMEOUT,
        MAX_TAR_STDOUT_BYTES,
        &mut is_cancelled,
    )
    .map_err(|source| CoreError::Io {
        path: archive_path.to_path_buf(),
        source,
    })?;

    if out.cancelled {
        return Ok(0);
    }
    if !out.status.success() {
        let stderr = decode_platform_bytes(&out.stderr);
        let msg = stderr.trim();
        let detail = if msg.is_empty() {
            format!("tar.exe 列表读取失败 (退出码 {:?})", out.status.code())
        } else {
            format!("tar.exe 列表读取失败: {msg}")
        };
        return Err(CoreError::Io {
            path: archive_path.to_path_buf(),
            source: io::Error::new(io::ErrorKind::InvalidData, detail),
        });
    }

    let listing = decode_platform_bytes(&out.stdout);
    let norm_prefix = inner_prefix.trim_matches(['/', '\\']).replace('\\', "/");
    let mut dirs: BTreeMap<String, Option<i64>> = BTreeMap::new();
    let mut files: BTreeMap<String, (u64, Option<i64>)> = BTreeMap::new();
    let mut count = 0usize;

    for raw_line in listing.split('\n') {
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        if line.is_empty() {
            continue;
        }
        count += 1;
        if count > MAX_LIBARCHIVE_ENTRIES {
            return Err(CoreError::Io {
                path: archive_path.to_path_buf(),
                source: io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("归档条目超过安全浏览上限 ({MAX_LIBARCHIVE_ENTRIES})"),
                ),
            });
        }
        if count.is_multiple_of(1024) && is_cancelled() {
            return Ok(0);
        }

        match classify_tar_verbose_line(line) {
            ParsedLine::Entry(entry) => {
                let rel = match strip_inner_prefix(&entry.path, &norm_prefix) {
                    Some(r) if !r.is_empty() => r,
                    _ => continue,
                };
                if let Some((head, _)) = rel.split_once('/') {
                    if !head.is_empty() {
                        dirs.entry(head.to_string())
                            .and_modify(|m| {
                                if m.is_none() {
                                    *m = entry.modified;
                                }
                            })
                            .or_insert(entry.modified);
                    }
                } else if entry.is_dir {
                    dirs.entry(rel.to_string()).or_insert(entry.modified);
                } else {
                    files.insert(rel.to_string(), (entry.size, entry.modified));
                }
            }
            ParsedLine::RejectedLink(Some(clean_path)) => {
                if let Some(rel) = strip_inner_prefix(&clean_path, &norm_prefix)
                    && !rel.contains('/')
                {
                    files.remove(rel);
                }
            }
            ParsedLine::RejectedLink(None) | ParsedLine::Ignored => {}
        }
    }

    if is_cancelled() {
        return Ok(0);
    }

    let base_virtual = if norm_prefix.is_empty() {
        archive_path.to_path_buf()
    } else {
        let mut p = archive_path.to_path_buf();
        for seg in norm_prefix.split('/').filter(|s| !s.is_empty()) {
            p.push(seg);
        }
        p
    };

    let mut total = 0usize;
    let mut batch = Vec::with_capacity(512);
    let mut emit = |entry: FileEntry| -> bool {
        total += 1;
        batch.push(entry);
        if batch.len() >= 512 {
            let chunk = std::mem::replace(&mut batch, Vec::with_capacity(512));
            return on_batch(chunk);
        }
        true
    };

    for (dir_name, modified) in dirs {
        if is_cancelled() {
            return Ok(total);
        }
        let path = base_virtual.join(&dir_name);
        if !emit(FileEntry::new(
            dir_name,
            path,
            FileKind::Directory,
            None,
            modified,
            EntryAttributes {
                readonly: true,
                ..EntryAttributes::default()
            },
        )) {
            return Ok(total);
        }
    }

    for (file_name, (size, modified)) in files {
        if is_cancelled() {
            return Ok(total);
        }
        let path = base_virtual.join(&file_name);
        if !emit(FileEntry::new(
            file_name,
            path,
            FileKind::File,
            Some(size),
            modified,
            EntryAttributes {
                readonly: true,
                ..EntryAttributes::default()
            },
        )) {
            return Ok(total);
        }
    }

    if !batch.is_empty() && !is_cancelled() {
        let _ = on_batch(batch);
    }
    Ok(total)
}

/// Safely extract a single archive member into a fresh unique temporary directory via Windows'
/// built-in `tar.exe`, preventing `-flag` injection via `--`, verifying the extracted file stays
/// strictly inside the staging directory and contains no symlink or NTFS reparse point, then
/// atomically publishing it to a dedicated unique output path preserving the member's basename.
pub fn extract_libarchive_member_to_temp(archive: &Path, inner_path: &str) -> io::Result<PathBuf> {
    let clean = sanitize_zip_member_path(inner_path).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "Invalid or unsafe archive member path",
        )
    })?;
    let file_name = clean
        .rsplit('/')
        .next()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "Empty archive member name"))?;

    let root = std::env::temp_dir().join("rs-explorer-libarchive");
    std::fs::create_dir_all(&root)?;
    let stage = TempDirGuard::create_unique(&root, ".stage")?;

    let staged_file = extract_into_stage(archive, &clean, stage.path())?;
    verify_safe_extracted_file(stage.path(), &staged_file)?;

    let publish_dir = create_unique_dir(&root, "out")?;
    let published_file = publish_dir.join(file_name);
    if let Err(err) = atomic_publish_no_replace(&staged_file, &published_file) {
        let _ = std::fs::remove_dir_all(&publish_dir);
        return Err(err);
    }
    Ok(published_file)
}

/// Parse a single `bsdtar -tvf` listing line, returning `Some(TarVerboseEntry)` only for safe
/// regular files (`-`) and directories (`d`). Rejects symlinks (`l`), hardlinks (`h`), device
/// nodes, Tar-Slip `..`, absolute paths, drive letters, and NUL bytes.
#[must_use]
pub fn parse_tar_verbose_line(line: &str) -> Option<TarVerboseEntry> {
    match classify_tar_verbose_line(line) {
        ParsedLine::Entry(entry) => Some(entry),
        ParsedLine::RejectedLink(_) | ParsedLine::Ignored => None,
    }
}

enum ParsedLine {
    Entry(TarVerboseEntry),
    RejectedLink(Option<String>),
    Ignored,
}

fn classify_tar_verbose_line(line: &str) -> ParsedLine {
    let line = line.strip_suffix('\r').unwrap_or(line);
    let Some((mode, after_mode)) = next_token(line) else {
        return ParsedLine::Ignored;
    };
    if mode.len() < 10 {
        return ParsedLine::Ignored;
    }
    let kind_char = mode.as_bytes()[0];
    let is_link = matches!(kind_char, b'l' | b'h');
    let is_dir_mode = kind_char == b'd';
    if kind_char != b'-' && !is_dir_mode && !is_link {
        return ParsedLine::Ignored;
    }

    let Some((_nlink, after_nlink)) = next_token(after_mode) else {
        return ParsedLine::Ignored;
    };
    let Some((_owner, after_owner)) = next_token(after_nlink) else {
        return ParsedLine::Ignored;
    };
    let Some((_group, after_group)) = next_token(after_owner) else {
        return ParsedLine::Ignored;
    };
    let Some((size_tok, after_size)) = next_token(after_group) else {
        return ParsedLine::Ignored;
    };
    let Ok(size) = size_tok.parse::<u64>() else {
        return ParsedLine::Ignored;
    };

    let Some((d1, after_d1)) = next_token(after_size) else {
        return ParsedLine::Ignored;
    };
    let Some((d2, after_d2)) = next_token(after_d1) else {
        return ParsedLine::Ignored;
    };
    let (modified, after_date) = if is_iso_date(d1) && d2.contains(':') {
        (parse_iso_datetime(d1, d2), after_d2)
    } else {
        let Some((d3, after_d3)) = next_token(after_d2) else {
            return ParsedLine::Ignored;
        };
        (parse_bsd_datetime(d1, d2, d3), after_d3)
    };

    let Some(raw_name) = after_date.strip_prefix(' ') else {
        return ParsedLine::Ignored;
    };
    if raw_name.is_empty() {
        return ParsedLine::Ignored;
    }

    if is_link {
        let link_name = if kind_char == b'l' {
            raw_name.split(" -> ").next().unwrap_or(raw_name)
        } else {
            raw_name.split(" link to ").next().unwrap_or(raw_name)
        };
        return ParsedLine::RejectedLink(sanitize_zip_member_path(link_name));
    }

    let is_dir = is_dir_mode || raw_name.ends_with('/') || raw_name.ends_with('\\');
    let Some(clean_path) = sanitize_zip_member_path(raw_name) else {
        return ParsedLine::Ignored;
    };

    ParsedLine::Entry(TarVerboseEntry {
        path: clean_path,
        is_dir,
        size: if is_dir { 0 } else { size },
        modified,
    })
}

fn next_token(input: &str) -> Option<(&str, &str)> {
    let trimmed = input.trim_start_matches([' ', '\t']);
    if trimmed.is_empty() {
        return None;
    }
    let end = trimmed.find([' ', '\t']).unwrap_or(trimmed.len());
    Some((&trimmed[..end], &trimmed[end..]))
}

fn strip_inner_prefix<'a>(clean: &'a str, norm_prefix: &str) -> Option<&'a str> {
    if norm_prefix.is_empty() {
        Some(clean)
    } else {
        clean.strip_prefix(norm_prefix)?.strip_prefix('/')
    }
}

fn is_iso_date(tok: &str) -> bool {
    let b = tok.as_bytes();
    b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && b[0..4].iter().all(u8::is_ascii_digit)
        && b[5..7].iter().all(u8::is_ascii_digit)
        && b[8..10].iter().all(u8::is_ascii_digit)
}

fn parse_iso_datetime(date: &str, time: &str) -> Option<i64> {
    let year: i32 = date[0..4].parse().ok()?;
    let month: u32 = date[5..7].parse().ok()?;
    let day: u32 = date[8..10].parse().ok()?;
    let mut parts = time.split(':');
    let hour: u32 = parts.next()?.parse().ok()?;
    let min: u32 = parts.next()?.parse().ok()?;
    let sec: u32 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    Local
        .with_ymd_and_hms(year, month, day, hour, min, sec.min(59))
        .single()
        .map(|dt| dt.timestamp())
}

fn parse_bsd_datetime(d1: &str, d2: &str, d3: &str) -> Option<i64> {
    let (month, day) = if let Some(m) = parse_month_token(d1) {
        (m, d2.parse::<u32>().ok()?)
    } else {
        let m = parse_month_token(d2)?;
        (m, d1.parse::<u32>().ok()?)
    };
    let (year, hour, min) = if let Some((h_str, m_str)) = d3.split_once(':') {
        let now = Local::now();
        let mut yr = now.year();
        if month > now.month() + 1 {
            yr -= 1;
        }
        (yr, h_str.parse::<u32>().ok()?, m_str.parse::<u32>().ok()?)
    } else {
        (d3.parse::<i32>().ok()?, 0, 0)
    };
    Local
        .with_ymd_and_hms(year, month, day, hour, min, 0)
        .single()
        .map(|dt| dt.timestamp())
}

fn parse_month_token(tok: &str) -> Option<u32> {
    if let Some(num) = tok.strip_suffix('月') {
        let m = num.parse::<u32>().ok()?;
        return (1..=12).contains(&m).then_some(m);
    }
    match tok.to_ascii_lowercase().as_str() {
        "jan" => Some(1),
        "feb" => Some(2),
        "mar" => Some(3),
        "apr" => Some(4),
        "may" => Some(5),
        "jun" => Some(6),
        "jul" => Some(7),
        "aug" => Some(8),
        "sep" => Some(9),
        "oct" => Some(10),
        "nov" => Some(11),
        "dec" => Some(12),
        _ => None,
    }
}

fn extract_into_stage(archive: &Path, clean: &str, stage: &Path) -> io::Result<PathBuf> {
    let tar_exe = resolve_system_tar_exe()?;
    if !archive.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "Archive file not found",
        ));
    }
    let rel_path = clean.replace('/', std::path::MAIN_SEPARATOR_STR);
    let expected = stage.join(&rel_path);

    let escaped = escape_bsdtar_glob(clean);
    let candidates = [escaped.clone(), format!("./{escaped}")];
    let mut last_err = String::new();
    for member_arg in &candidates {
        let mut cmd = build_tar_command(&tar_exe);
        cmd.arg("-x")
            .arg("-f")
            .arg(archive)
            .arg("-C")
            .arg(stage)
            .arg("--no-same-owner")
            .arg("--no-same-permissions")
            .arg("--")
            .arg(member_arg);
        let out = run_bounded_command(cmd, TAR_INVOCATION_TIMEOUT, 64 * 1024, &mut || false)?;
        if out.status.success() && std::fs::symlink_metadata(&expected).is_ok() {
            return Ok(expected);
        }
        let err = decode_platform_bytes(&out.stderr);
        if !err.trim().is_empty() {
            last_err = err.trim().to_string();
        }
    }

    Err(io::Error::new(
        io::ErrorKind::NotFound,
        if last_err.is_empty() {
            format!("Failed to extract archive member: {clean}")
        } else {
            format!("Failed to extract archive member {clean}: {last_err}")
        },
    ))
}

/// Escape `bsdtar` fnmatch metacharacters (`[`, `*`, `?`) using bracket classes so literal
/// filenames like `[2026] report.txt` extract safely on Windows and wildcard injection fails.
#[must_use]
pub fn escape_bsdtar_glob(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    for ch in path.chars() {
        match ch {
            '[' | '*' | '?' => {
                out.push('[');
                out.push(ch);
                out.push(']');
            }
            _ => out.push(ch),
        }
    }
    out
}

#[cfg(test)]
#[path = "libarchive_tests.rs"]
mod tests;

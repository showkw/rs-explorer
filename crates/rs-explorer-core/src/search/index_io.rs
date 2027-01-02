use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use crate::entry::DriveKind;
use crate::fs_win::list_drives;
use crate::search::instant_index::{
    FLAG_NON_ASCII, InstantIndex, MAX_INDEX_ENTRIES, PackedEntry, index_trigrams_name,
};

const MAGIC: &[u8; 8] = b"RSEXIDX2";
const VERSION: u32 = 2;
const MIN_NON_C_FREE_BYTES: u64 = 1024 * 1024 * 1024;
static INDEX_BASE_DIR: OnceLock<Option<PathBuf>> = OnceLock::new();

/// Persist this lean index atomically (`.tmp` + `sync_all()` + replace, ~4–7 MB/drive).
pub(crate) fn save_index_to_file(idx: &InstantIndex, dest: &Path) -> std::io::Result<()> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
        mark_cache_root_hidden(parent);
    }
    let tmp = dest.with_extension("bin.tmp");
    let write_res = (|| -> std::io::Result<()> {
        let file = File::create(&tmp)?;
        let mut w = BufWriter::with_capacity(64 * 1024, file);
        w.write_all(MAGIC)?;
        w.write_all(&VERSION.to_le_bytes())?;
        let root_bytes = idx.root.to_string_lossy();
        let rb = root_bytes.as_bytes();
        w.write_all(&(rb.len() as u32).to_le_bytes())?;
        w.write_all(rb)?;
        w.write_all(&(idx.entries.len() as u32).to_le_bytes())?;
        w.write_all(&(idx.names_utf8.len() as u32).to_le_bytes())?;
        w.write_all(&idx.names_utf8)?;
        for e in &idx.entries {
            w.write_all(&e.parent_idx.to_le_bytes())?;
            w.write_all(&e.name_off.to_le_bytes())?;
            w.write_all(&e.name_len.to_le_bytes())?;
            w.write_all(&[e.flags])?;
            w.write_all(&e.size.to_le_bytes())?;
            w.write_all(&e.modified_unix.to_le_bytes())?;
        }
        w.flush()?;
        w.into_inner()?.sync_all()?;
        Ok(())
    })();
    if let Err(err) = write_res {
        let _ = fs::remove_file(&tmp);
        return Err(err);
    }
    atomic_replace_file(&tmp, dest)
}

/// Load a compact persisted snapshot (~15–40 ms) and rebuild 3-gram postings in RAM.
pub(crate) fn load_index_from_file(src: &Path) -> std::io::Result<InstantIndex> {
    let file = File::open(src)?;
    let mut r = BufReader::with_capacity(64 * 1024, file);
    let mut magic = [0u8; 8];
    r.read_exact(&mut magic)?;
    if &magic != MAGIC {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "invalid index magic",
        ));
    }
    let ver = read_u32(&mut r)?;
    if ver != VERSION {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "unsupported index version",
        ));
    }
    let root_len = read_u32(&mut r)? as usize;
    if root_len > 4096 {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "invalid root path length",
        ));
    }
    let mut root_buf = vec![0u8; root_len];
    r.read_exact(&mut root_buf)?;
    let root = PathBuf::from(String::from_utf8_lossy(&root_buf).into_owned());

    let count = read_u32(&mut r)? as usize;
    let utf8_len = read_u32(&mut r)? as usize;
    if count > MAX_INDEX_ENTRIES || utf8_len > 64 * 1024 * 1024 {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "corrupt index dimensions",
        ));
    }

    let mut names_utf8 = vec![0u8; utf8_len];
    r.read_exact(&mut names_utf8)?;

    let mut entries = Vec::with_capacity(count);
    let mut trigrams = HashMap::with_capacity((count / 2).min(32_768));
    let mut saturated_trigrams = HashSet::new();
    let mut rec = [0u8; 27];

    for id in 0..count {
        r.read_exact(&mut rec)?;
        let parent_idx = u32::from_le_bytes(rec[0..4].try_into().unwrap_or([0; 4]));
        let name_off = u32::from_le_bytes(rec[4..8].try_into().unwrap_or([0; 4]));
        let name_len = u16::from_le_bytes(rec[8..10].try_into().unwrap_or([0; 2]));
        let flags = rec[10];
        let size = u64::from_le_bytes(rec[11..19].try_into().unwrap_or([0; 8]));
        let modified_unix = i64::from_le_bytes(rec[19..27].try_into().unwrap_or([0; 8]));

        let u_end = (name_off as usize).saturating_add(name_len as usize);
        if u_end > names_utf8.len() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "out-of-bounds index offset",
            ));
        }
        let name_str = std::str::from_utf8(&names_utf8[name_off as usize..u_end]).unwrap_or("");
        entries.push(PackedEntry {
            parent_idx,
            name_off,
            name_len,
            flags,
            size,
            modified_unix,
        });
        index_trigrams_name(
            id as u32,
            name_str,
            (flags & FLAG_NON_ASCII) == 0,
            &mut trigrams,
            &mut saturated_trigrams,
        );
    }

    let mut loaded =
        InstantIndex::from_parts(root, entries, names_utf8, trigrams, saturated_trigrams);
    loaded.shrink_after_build();
    Ok(loaded)
}

/// Non-blocking O(1) read of the already-resolved index directory (returns `None` until a
/// background worker initializes it, so UI render / diagnostics never touch drives or disk).
#[must_use]
pub fn cached_index_dir() -> Option<PathBuf> {
    if let Some(override_dir) = std::env::var_os("RS_EXPLORER_INDEX_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
    {
        return Some(override_dir);
    }
    INDEX_BASE_DIR.get().cloned().flatten()
}

/// Resolved base directory where 3-gram drive index snapshots are stored (background worker only).
#[must_use]
pub fn preferred_index_dir() -> Option<PathBuf> {
    if let Some(override_dir) = std::env::var_os("RS_EXPLORER_INDEX_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
    {
        return Some(override_dir);
    }
    INDEX_BASE_DIR
        .get_or_init(resolve_preferred_index_dir)
        .clone()
}

/// Preferred per-drive binary snapshot path:
/// 1. `RS_EXPLORER_INDEX_DIR` override when explicitly configured.
/// 2. First fixed local non-`C:` drive with ≥ 1 GB free space (`<Drive>:\.rs-explorer-cache\indexes\`),
///    avoiding unnecessary writes/space usage on the `C:` system volume!
/// 3. Fallback to `%LOCALAPPDATA%\rs-explorer\indexes\` only on single-drive (`C:`-only) systems.
#[must_use]
pub fn index_snapshot_path(drive_letter: char) -> Option<PathBuf> {
    let up = drive_letter.to_ascii_uppercase();
    let file_name = format!("drive_{up}_v2.bin");
    preferred_index_dir().map(|dir| dir.join(file_name))
}

fn resolve_preferred_index_dir() -> Option<PathBuf> {
    // Prefer the first non-C fixed local drive with >= 1 GiB free space (keeps C: SSD clean).
    for drive in list_drives() {
        if drive.drive_kind != DriveKind::Fixed || drive.free_bytes < MIN_NON_C_FREE_BYTES {
            continue;
        }
        let Some(letter) = drive.letter.chars().next().map(|c| c.to_ascii_uppercase()) else {
            continue;
        };
        if letter == 'C' {
            continue;
        }
        let candidate = PathBuf::from(format!(r"{letter}:\.rs-explorer-cache\indexes"));
        if fs::create_dir_all(&candidate).is_ok() {
            mark_cache_root_hidden(&candidate);
            cleanup_legacy_c_snapshots();
            return Some(candidate);
        }
    }

    // Fallback for single-drive (C:-only) hosts and CI runners.
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("XDG_CACHE_HOME").map(PathBuf::from))?;
    Some(base.join("rs-explorer").join("indexes"))
}

fn cleanup_legacy_c_snapshots() {
    if let Some(local) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) {
        let old_dir = local.join("rs-explorer").join("indexes");
        if old_dir.is_dir() {
            let _ = fs::remove_dir_all(&old_dir);
        }
    }
}

#[cfg(windows)]
fn mark_cache_root_hidden(indexes_dir: &Path) {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_HIDDEN, FILE_FLAGS_AND_ATTRIBUTES, GetFileAttributesW, SetFileAttributesW,
    };
    use windows::core::PCWSTR;

    let Some(cache_root) = indexes_dir.parent() else {
        return;
    };
    if cache_root
        .file_name()
        .is_none_or(|n| n.to_string_lossy() != ".rs-explorer-cache")
    {
        return;
    }
    let wide: Vec<u16> = cache_root
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect();
    // SAFETY: `wide` is NUL-terminated UTF-16 valid across Win32 attribute queries/updates.
    unsafe {
        let cur = GetFileAttributesW(PCWSTR(wide.as_ptr()));
        if cur != u32::MAX && (cur & FILE_ATTRIBUTE_HIDDEN.0) == 0 {
            let _ = SetFileAttributesW(
                PCWSTR(wide.as_ptr()),
                FILE_FLAGS_AND_ATTRIBUTES(cur | FILE_ATTRIBUTE_HIDDEN.0),
            );
        }
    }
}

#[cfg(not(windows))]
fn mark_cache_root_hidden(_indexes_dir: &Path) {}

fn read_u32(r: &mut impl Read) -> std::io::Result<u32> {
    let mut b = [0u8; 4];
    r.read_exact(&mut b)?;
    Ok(u32::from_le_bytes(b))
}

#[cfg(windows)]
fn atomic_replace_file(tmp: &Path, dest: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Storage::FileSystem::{
        MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW,
    };
    use windows::core::PCWSTR;

    let src_w: Vec<u16> = tmp.as_os_str().encode_wide().chain(Some(0)).collect();
    let dst_w: Vec<u16> = dest.as_os_str().encode_wide().chain(Some(0)).collect();
    // SAFETY: Both paths are NUL-terminated UTF-16 buffers valid across `MoveFileExW`.
    unsafe {
        MoveFileExW(
            PCWSTR(src_w.as_ptr()),
            PCWSTR(dst_w.as_ptr()),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    }
    .map_err(|e| std::io::Error::from_raw_os_error(e.code().0))
}

#[cfg(not(windows))]
fn atomic_replace_file(tmp: &Path, dest: &Path) -> std::io::Result<()> {
    fs::rename(tmp, dest)
}

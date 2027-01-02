use std::collections::{HashMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};

#[cfg(windows)]
use crate::entry::DriveKind;
#[cfg(windows)]
use crate::fs_win::list_drives;
#[cfg(windows)]
use crate::ipc::win_sec::{
    SE_FILE_OBJECT, create_private_directory, current_user_sid_hash_hex,
    verify_handle_owned_by_current_user, verify_handle_private_dacl,
};
use crate::ipc::win_sec::{has_reparse_point_in_chain, is_reparse_point_path};
use crate::search::instant_index::{
    FLAG_NON_ASCII, InstantIndex, MAX_INDEX_ENTRIES, PackedEntry, index_trigrams_name,
};

const MAGIC: &[u8; 8] = b"RSEXIDX2";
const VERSION: u32 = 2;
#[cfg(windows)]
const MIN_NON_C_FREE_BYTES: u64 = 1024 * 1024 * 1024;
static INDEX_BASE_DIR: OnceLock<Option<PathBuf>> = OnceLock::new();
static TMP_NONCE: AtomicU64 = AtomicU64::new(1);

fn open_unique_temp_no_reparse(dest: &Path) -> std::io::Result<(PathBuf, File)> {
    let parent = dest
        .parent()
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidInput, "missing parent"))?;
    let stem = dest.file_stem().and_then(|s| s.to_str()).unwrap_or("index");
    let pid = std::process::id();
    for _ in 0..16 {
        let seq = TMP_NONCE.fetch_add(1, Ordering::Relaxed);
        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let tmp = parent.join(format!("{stem}.{pid}.{seq}.{ts:x}.tmp"));
        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
            opts.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
        }
        match opts.open(&tmp) {
            Ok(f) => return Ok((tmp, f)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        "failed to allocate unique temp index file",
    ))
}

fn expected_drive_from_snapshot_name(path: &Path) -> Option<char> {
    let name = path.file_name()?.to_str()?;
    let bytes = name.as_bytes();
    if bytes.len() == 14
        && name.starts_with("drive_")
        && name.ends_with("_v2.bin")
        && bytes[6].is_ascii_alphabetic()
    {
        return Some((bytes[6] as char).to_ascii_uppercase());
    }
    None
}

/// Persist this lean index atomically using a unique `CREATE_NEW` temp file and full-chain
/// reparse/private-directory verification.
pub fn save_index_to_file(idx: &InstantIndex, dest: &Path) -> std::io::Result<()> {
    if let Some(parent) = dest.parent() {
        if has_reparse_point_in_chain(parent) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                "refusing to write index into reparse-point directory chain",
            ));
        }
        #[cfg(windows)]
        if is_non_c_private_cache_path(parent) {
            if let Some(cache_root) = parent.parent() {
                create_private_directory(cache_root)?;
            }
            create_private_directory(parent)?;
        } else {
            fs::create_dir_all(parent)?;
        }
        #[cfg(not(windows))]
        fs::create_dir_all(parent)?;
        mark_cache_root_hidden(parent);
    }
    if is_reparse_point_path(dest) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "refusing to overwrite reparse-point index file",
        ));
    }
    let (tmp, file) = open_unique_temp_no_reparse(dest)?;
    let write_res = (|| -> std::io::Result<()> {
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

/// Load a compact persisted snapshot (~15–40 ms) after verifying non-reparse chain, Owner SID,
/// private cache DACL (when under non-C cache), drive-root binding, entry path safety, and
/// exact `FLAG_NON_ASCII` integrity.
pub fn load_index_from_file(src: &Path) -> std::io::Result<InstantIndex> {
    if has_reparse_point_in_chain(src) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "refusing to load index from reparse point chain",
        ));
    }
    #[cfg(windows)]
    if let Some(parent) = src.parent()
        && is_non_c_private_cache_path(parent)
    {
        if let Some(cache_root) = parent.parent() {
            create_private_directory(cache_root)?;
        }
        create_private_directory(parent)?;
    }
    let mut open_opts = OpenOptions::new();
    open_opts.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        open_opts.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let file = open_opts.open(src)?;
    #[cfg(windows)]
    {
        use std::os::windows::io::AsHandle;
        if !verify_handle_owned_by_current_user(file.as_handle(), SE_FILE_OBJECT) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                "refusing to load index file not owned by current user SID",
            ));
        }
        if src.parent().is_some_and(is_non_c_private_cache_path)
            && !verify_handle_private_dacl(file.as_handle(), SE_FILE_OBJECT, false)
        {
            return Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                "refusing to load non-C index file with non-private foreign ACEs",
            ));
        }
    }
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
    if root_len == 0 || root_len > 4096 {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "invalid root path length",
        ));
    }
    let mut root_buf = vec![0u8; root_len];
    r.read_exact(&mut root_buf)?;
    let root_str = std::str::from_utf8(&root_buf)
        .map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidData, "non-utf8 root path"))?;
    if let Some(expected_drive) = expected_drive_from_snapshot_name(src) {
        let expected_root = format!(r"{expected_drive}:\");
        if !root_str.eq_ignore_ascii_case(&expected_root) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "index snapshot root does not match expected drive letter",
            ));
        }
    }
    let root = PathBuf::from(root_str);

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
        let name_str =
            std::str::from_utf8(&names_utf8[name_off as usize..u_end]).map_err(|_| {
                std::io::Error::new(std::io::ErrorKind::InvalidData, "invalid utf8 index entry")
            })?;
        // Reject path separators, colons, NULs, or dot traversal so `PathBuf::push` can never
        // override `self.root` with an attacker-controlled UNC or cross-drive path.
        if name_str.is_empty()
            || name_str == "."
            || name_str == ".."
            || name_str.contains(['\\', '/', ':', '\0'])
        {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "invalid path characters in index entry name",
            ));
        }
        if parent_idx != u32::MAX && ((parent_idx as usize) >= count || parent_idx == id as u32) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "out-of-bounds or cyclic parent_idx in index snapshot",
            ));
        }
        // Enforce `FLAG_NON_ASCII` invariant strictly so `instant_index.rs` ASCII fast-path SAFETY holds.
        let is_ascii = name_str.is_ascii();
        if ((flags & FLAG_NON_ASCII) == 0) != is_ascii {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "corrupted FLAG_NON_ASCII metadata in index snapshot",
            ));
        }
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
            is_ascii,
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
/// 2. First fixed local non-`C:` drive with >= 1 GB free space using a top-level per-user
///    SID-hashed private directory (`<Drive>:\.rs-explorer-cache-<sid_hash>\indexes\`).
/// 3. Fallback to `%LOCALAPPDATA%\rs-explorer\indexes\` on single-drive (`C:`-only) hosts.
#[must_use]
pub fn index_snapshot_path(drive_letter: char) -> Option<PathBuf> {
    let up = drive_letter.to_ascii_uppercase();
    let file_name = format!("drive_{up}_v2.bin");
    preferred_index_dir().map(|dir| dir.join(file_name))
}

#[cfg(windows)]
fn is_non_c_private_cache_path(dir: &Path) -> bool {
    dir.parent()
        .and_then(Path::file_name)
        .is_some_and(|n| n.to_string_lossy().starts_with(".rs-explorer-cache-"))
}

fn resolve_preferred_index_dir() -> Option<PathBuf> {
    // Prefer the first non-C fixed local drive with >= 1 GiB free space using a top-level
    // per-user SID-hashed directory (`<Drive>:\.rs-explorer-cache-<sid_hash>\indexes\`) with NO
    // shared mutable parent directory, protected by a non-inherited user-only DACL (blocks
    // cross-user rename hijacking, privacy leaks, in-place poisoning, and junction redirection).
    #[cfg(windows)]
    if let Some(sid_hash) = current_user_sid_hash_hex() {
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
            let user_root = PathBuf::from(format!(r"{letter}:\.rs-explorer-cache-{sid_hash}"));
            if create_private_directory(&user_root).is_err() {
                continue;
            }
            let indexes_dir = user_root.join("indexes");
            if create_private_directory(&indexes_dir).is_ok() {
                mark_cache_root_hidden(&indexes_dir);
                cleanup_legacy_c_snapshots();
                return Some(indexes_dir);
            }
        }
    }

    // Fallback for single-drive (C:-only) hosts, CI runners, or non-C security fallback.
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("XDG_CACHE_HOME").map(PathBuf::from))?;
    let local_indexes = base.join("rs-explorer").join("indexes");
    let _ = fs::create_dir_all(&local_indexes);
    Some(local_indexes)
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
        .is_none_or(|n| !n.to_string_lossy().starts_with(".rs-explorer-cache-"))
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
